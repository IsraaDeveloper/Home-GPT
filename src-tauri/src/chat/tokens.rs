//! Perhitungan konteks: perkiraan token prompt, kalibrasi dengan usage asli provider,
//! dan penentuan apakah request berikutnya masih muat.
//!
//! Strategi (plan.md §6):
//! 1. Hitung estimasi lokal dengan `tiktoken-rs` (o200k/cl100k) untuk model yang dikenali;
//!    model lain (Llama, Gemini, dsb.) memakai estimator `chars/4 + overhead`.
//! 2. Setelah provider membalas dengan `usage` asli, hitung rasio `actual / estimate`
//!    dan simpan EMA per model di tabel `model_token_calibration`.
//! 3. Estimasi final = estimasi lokal × rasio. Jadi meter tetap akurat walau tokenizer
//!    provider berbeda.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::providers::chat_types::ChatMessage;
use crate::providers::dialect::ToolSpec;

/// Token cadangan per pesan untuk overhead format chat (role, separator).
const PER_MESSAGE_OVERHEAD: i64 = 4;
/// Overhead tetap pembuka percakapan.
const CONVERSATION_OVERHEAD: i64 = 3;
/// Overhead per definisi tool.
const PER_TOOL_OVERHEAD: i64 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    O200k,
    Cl100k,
    Estimate,
}

/// Pilih encoding berdasarkan nama model. Aturan mengikuti model OpenAI modern;
/// model non-OpenAI memakai `Estimate` lalu dikoreksi usage.
pub fn encoding_for_model(model_id: &str) -> Encoding {
    let m = model_id.to_ascii_lowercase();
    let base = m.rsplit('/').next().unwrap_or(&m);
    if base.starts_with("gpt-4o")
        || base.starts_with("gpt-4.1")
        || base.starts_with("gpt-4.5")
        || base.starts_with("gpt-5")
        || base.starts_with("o1")
        || base.starts_with("o3")
        || base.starts_with("o4")
        || base.starts_with("chatgpt-4o")
    {
        return Encoding::O200k;
    }
    if base.starts_with("gpt-4")
        || base.starts_with("gpt-3.5")
        || base.starts_with("text-embedding-3")
        || base.starts_with("text-embedding-ada")
    {
        return Encoding::Cl100k;
    }
    // Claude memakai tokenizer sendiri (kira-kira mirip cl100k untuk teks Inggris, lebih boros untuk non-Inggris);
    // mulai dari Estimate lalu koreksi dengan usage asli.
    Encoding::Estimate
}

/// Tokenisasi satu potong teks.
pub fn count_text(encoding: Encoding, text: &str) -> i64 {
    if text.is_empty() {
        return 0;
    }
    match encoding {
        Encoding::O200k => tiktoken_rs::o200k_base_singleton().count_with_special_tokens(text) as i64,
        Encoding::Cl100k => tiktoken_rs::cl100k_base_singleton().count_with_special_tokens(text) as i64,
        Encoding::Estimate => estimate_text(text),
    }
}

/// Estimator cadangan: ~4 karakter per token untuk teks Latin, ~1 token per karakter CJK.
pub fn estimate_text(text: &str) -> i64 {
    let mut chars = 0i64;
    let mut wide = 0i64;
    for ch in text.chars() {
        if ch.is_ascii() {
            chars += 1;
        } else if ch as u32 > 0x2E80 {
            wide += 1; // CJK, aksara Asia Timur
        } else {
            chars += 1;
        }
    }
    (chars + 3) / 4 + wide
}

/// Estimasi token satu pesan chat (konten + tool_calls).
pub fn count_message(encoding: Encoding, m: &ChatMessage) -> i64 {
    let mut total = PER_MESSAGE_OVERHEAD + count_text(encoding, &m.content);
    for tc in &m.tool_calls {
        total += count_text(encoding, &tc.name) + count_text(encoding, &tc.arguments) + 3;
    }
    if let Some(name) = &m.tool_name {
        total += count_text(encoding, name);
    }
    total
}

/// Estimasi token definisi tools (dikirim di setiap request yang memakai tool).
pub fn count_tools(encoding: Encoding, tools: &[ToolSpec]) -> i64 {
    if tools.is_empty() {
        return 0;
    }
    let mut total = 0i64;
    for t in tools {
        total += PER_TOOL_OVERHEAD + count_text(encoding, &t.name) + count_text(encoding, &t.description);
        total += count_text(encoding, &t.parameters.to_string());
    }
    total
}

/// Total estimasi prompt mentah (belum dikalibrasi) untuk satu request.
pub fn estimate_prompt_raw(encoding: Encoding, system: Option<&str>, messages: &[ChatMessage], tools: &[ToolSpec]) -> i64 {
    let mut total = CONVERSATION_OVERHEAD;
    if let Some(s) = system {
        total += PER_MESSAGE_OVERHEAD + count_text(encoding, s);
    }
    for m in messages {
        total += count_message(encoding, m);
    }
    total += count_tools(encoding, tools);
    total
}

/* ---------------------------------- Kalibrasi --------------------------------- */

#[derive(Clone, Copy, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Calibration {
    pub ratio: f64,
    pub samples: i64,
}

pub fn load_calibration(conn: &Connection, model_pk: &str) -> Calibration {
    let row: Option<(f64, i64)> = conn
        .query_row(
            "SELECT ratio, samples FROM model_token_calibration WHERE model_id = ?1",
            params![model_pk],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .ok()
        .flatten();
    match row {
        Some((ratio, samples)) if ratio.is_finite() && ratio > 0.2 && ratio < 5.0 => Calibration { ratio, samples },
        _ => Calibration { ratio: 1.0, samples: 0 },
    }
}

/// Perbarui EMA rasio actual/estimate dari usage asli provider. `actual_prompt` harus
/// mencakup system + riwayat + tools (sama seperti yang dihitung `estimate_prompt_raw`).
pub fn update_calibration(conn: &Connection, model_pk: &str, raw_estimate: i64, actual_prompt: i64) -> Calibration {
    if raw_estimate < 200 || actual_prompt < 50 {
        return load_calibration(conn, model_pk); // sampel terlalu kecil, tidak informatif
    }
    let observed = (actual_prompt as f64 / raw_estimate as f64).clamp(0.2, 5.0);
    let current = load_calibration(conn, model_pk);
    // Bobot EMA: 0.35 setelah beberapa sampel, lebih besar saat masih baru.
    let alpha = if current.samples == 0 { 0.7 } else if current.samples < 4 { 0.45 } else { 0.3 };
    let ratio = current.ratio * (1.0 - alpha) + observed * alpha;
    let samples = current.samples + 1;
    let _ = conn.execute(
        "INSERT INTO model_token_calibration (model_id, ratio, samples, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(model_id) DO UPDATE SET ratio = excluded.ratio, samples = excluded.samples, updated_at = excluded.updated_at",
        params![model_pk, ratio, samples, crate::db::now_iso()],
    );
    Calibration { ratio, samples }
}

/* ---------------------------------- Status konteks ---------------------------------- */

/// Ringkasan pemakaian konteks untuk satu sesi (dihitung backend, ditampilkan UI).
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ContextStatus {
    /// Estimasi token prompt untuk request berikutnya (system + riwayat + tools), sudah dikalibrasi.
    pub used: i64,
    /// Batas context window model.
    pub total: i64,
    /// Token output yang direservasi untuk jawaban berikutnya.
    pub reserved_output: i64,
    /// Sumber angka `used`: "estimate" (lokal) atau "usage" (dari provider).
    pub source: String,
    /// True bila request berikutnya tidak muat → chat diblokir sampai compact.
    pub blocked: bool,
    /// Persentase terpakai (0-100), dibulatkan.
    pub percent: f64,
    /// Token prompt aktual dari provider pada panggilan terakhir (kalau ada).
    pub last_actual_input: Option<i64>,
    /// Model yang dipakai untuk perhitungan ini.
    pub model_id: Option<String>,
    /// Encoding yang dipakai ("o200k", "cl100k", "estimate").
    pub encoding: String,
    /// Jumlah pesan di sesi.
    pub message_count: i64,
    /// Ringkasan compact (kalau sesi ini hasil compact): token ringkasan.
    pub summary_tokens: Option<i64>,
}

/// Hitungan request berikutnya yang dikembalikan bersama `ContextStatus`.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct PromptBudget {
    pub raw_estimate: i64,
    pub calibrated_estimate: i64,
    pub reserved_output: i64,
    /// Sisa ruang untuk prompt setelah reservasi output.
    pub usable: i64,
    pub fits: bool,
}

/// Hitung apakah prompt muat. `max_output` adalah output token efektif yang direservasi
/// (sudah dibatasi agar selalu menyisakan ruang untuk prompt).
/// `max_output`: output token yang direservasi untuk jawaban (sudah dibatasi di pemanggil
/// dengan `tokens::effective_max_output`). Bukan nilai konfigurasi mentah.
pub fn budget(raw_estimate: i64, calibration: Calibration, context_window: i64, reserved_output: i64) -> PromptBudget {
    let calibrated = ((raw_estimate as f64) * calibration.ratio).round() as i64;
    // Output efektif: minimal 1 token dan tidak melebihi setengah context window.
    let reserved = reserved_output.clamp(1, (context_window / 2).max(1));
    let usable = (context_window - reserved).max(0);
    PromptBudget {
        raw_estimate,
        calibrated_estimate: calibrated,
        reserved_output: reserved,
        usable,
        fits: calibrated <= usable,
    }
}

/// Daftar definisi tools yang dipakai untuk estimasi prompt (sama dengan yang dikirim ke model).
pub fn prompt_for_tools() -> Vec<ToolSpec> {
    crate::tools::registry::specs()
        .into_iter()
        .map(|s| ToolSpec {
            name: s["name"].as_str().unwrap_or("").to_string(),
            description: s["description"].as_str().unwrap_or("").to_string(),
            parameters: s["parameters"].clone(),
        })
        .collect()
}

/// Output token efektif untuk request: kecilkan bila context window sempit sehingga prompt punya ruang.
/// (Tidak dipakai di versi ini; disimpan untuk referensi bila kebijakan reservasi berubah.)
#[allow(dead_code)]
pub fn effective_max_output(context_window: i64, configured_max_output: i64) -> i64 {
    let cap = (context_window / 2).max(256);
    configured_max_output.clamp(1, 32_768).min(cap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::chat_types::ToolCall;
    use serde_json::json;

    #[test]
    fn encoding_rules() {
        assert_eq!(encoding_for_model("gpt-4o-mini"), Encoding::O200k);
        assert_eq!(encoding_for_model("openai/gpt-4.1"), Encoding::O200k);
        assert_eq!(encoding_for_model("o3-mini"), Encoding::O200k);
        assert_eq!(encoding_for_model("gpt-4-turbo"), Encoding::Cl100k);
        assert_eq!(encoding_for_model("gpt-3.5-turbo"), Encoding::Cl100k);
        assert_eq!(encoding_for_model("claude-sonnet-4-5"), Encoding::Estimate);
        assert_eq!(encoding_for_model("mock-gpt-4o"), Encoding::Estimate);
    }

    #[test]
    fn text_counts_are_plausible() {
        let o = count_text(Encoding::O200k, "Halo dunia, ini tes tokenizer.");
        assert!((5..=14).contains(&o), "o200k={o}");
        assert!(count_text(Encoding::Cl100k, "the quick brown fox jumps over the lazy dog") > 5);
        assert_eq!(count_text(Encoding::Estimate, ""), 0);
        // 40 karakter ASCII → 10 token (chars/4)
        assert_eq!(estimate_text(&"a".repeat(40)), 10);
        // CJK dihitung per karakter
        assert!(estimate_text("你好世界") >= 4);
    }

    #[test]
    fn prompt_estimate_grows_with_history_and_tools() {
        let sys = "Kamu asisten.";
        let tools = vec![ToolSpec { name: "read_file".into(), description: "Baca file teks".into(), parameters: json!({"type":"object","properties":{"path":{"type":"string"}}}) }];
        let one = estimate_prompt_raw(Encoding::O200k, Some(sys), &[ChatMessage::user("halo")], &tools);
        let two = estimate_prompt_raw(Encoding::O200k, Some(sys), &[ChatMessage::user("halo"), ChatMessage::assistant("hai", vec![])], &tools);
        let no_tools = estimate_prompt_raw(Encoding::O200k, Some(sys), &[ChatMessage::user("halo")], &[]);
        assert!(two > one);
        assert!(one > no_tools);
        // tool_calls ikut dihitung
        let with_call = estimate_prompt_raw(
            Encoding::O200k,
            None,
            &[ChatMessage::assistant("", vec![ToolCall { id: "c1".into(), name: "read_file".into(), arguments: r#"{"path":"a.txt"}"#.into() }])],
            &[],
        );
        assert!(with_call > 10);
    }

    #[test]
    fn calibration_moves_towards_observed_ratio() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE model_token_calibration (model_id TEXT PRIMARY KEY, ratio REAL NOT NULL DEFAULT 1.0, samples INTEGER NOT NULL DEFAULT 0, updated_at TEXT NOT NULL);").unwrap();
        let c0 = load_calibration(&conn, "m");
        assert_eq!(c0.ratio, 1.0);
        // Provider melaporkan 1.5x lebih banyak token dari estimasi.
        let c1 = update_calibration(&conn, "m", 1000, 1500);
        assert!(c1.ratio > 1.2 && c1.ratio < 1.5, "ratio={}", c1.ratio);
        assert_eq!(c1.samples, 1);
        let c2 = update_calibration(&conn, "m", 1000, 1500);
        assert!(c2.ratio > c1.ratio);
        // Sampel kecil diabaikan
        let c3 = update_calibration(&conn, "m", 50, 500);
        assert_eq!(c3.samples, 2);
        // Rasio liar dijepit
        let c4 = update_calibration(&conn, "m", 1000, 999_999);
        assert!(c4.ratio <= 5.0);
    }

    #[test]
    fn budget_blocks_only_when_prompt_does_not_fit() {
        let cal = Calibration { ratio: 1.0, samples: 1 };
        let ok = budget(50_000, cal, 128_000, 8_192);
        assert!(ok.fits);
        assert_eq!(ok.reserved_output, 8_192);
        assert_eq!(ok.usable, 128_000 - 8_192);

        let tight = budget(120_000, cal, 128_000, 8_192);
        assert!(!tight.fits, "120k prompt + 8k output > 128k harusnya tidak muat");

        // Boundary: pas di batas masih muat
        let edge = budget(128_000 - 8_192, cal, 128_000, 8_192);
        assert!(edge.fits);

        // Kalibrasi 1.5x membuat prompt yang tadinya muat jadi tidak muat
        let heavy = budget(100_000, Calibration { ratio: 1.5, samples: 5 }, 128_000, 8_192);
        assert_eq!(heavy.calibrated_estimate, 150_000);
        assert!(!heavy.fits);
    }

        // Output terendah 256 token tetapi bisa lebih kecil bila jendela konteksnya memang sangat sempit.
    #[test]
    fn effective_output_shrinks_for_small_windows() {
        assert_eq!(effective_max_output(128_000, 8_192), 8_192);
        assert_eq!(effective_max_output(4_000, 4_000), 2_000);
        assert_eq!(effective_max_output(128_000, 100_000), 32_768);
        // Lantai 256 token reservasi output: untuk jendela sangat sempit prompt tetap harus muat sisanya.
        assert_eq!(effective_max_output(500, 1_000), 256);
        assert_eq!(effective_max_output(2_000, 10_000), 1_000);
    }
}
