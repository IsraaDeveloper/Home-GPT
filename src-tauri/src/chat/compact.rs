//! Compact konteks: rangkum transkrip sesi lama, buat sesi lanjutan, arsipkan sesi lama.
//!
//! Alur (plan.md Â§6):
//! 1. Ambil transkrip sesi (user, assistant, ringkasan tool) menjadi teks.
//! 2. Rangkum dengan model yang sama tanpa tools (non-stream). Bila transkrip terlalu
//!    panjang untuk satu panggilan â†’ map-reduce: potong per ~55% usable window, rangkum
//!    tiap potong, lalu gabungkan ringkasan-ringkasannya.
//! 3. Sesi baru dibuat ("Judul (lanjutan)"), parent_session_id = sesi lama, berisi satu
//!    pesan user bertanda `__compact_summary__` dengan ringkasan.
//! 4. Sesi lama diarsipkan, compacted_into = sesi baru.

use rusqlite::params;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::chat::messages::load_history;
use crate::chat::resolve::resolve_model;
use crate::chat::store as store;
use crate::chat::tokens::{
    encoding_for_model, estimate_prompt_raw, estimate_text, load_calibration, ContextStatus,
};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::providers::chat_types::ChatMessage;
use crate::providers::dialect::{build_anthropic_body, build_openai_body, RequestOptions};
use crate::providers::http::{auth_headers, status_error};
use crate::providers::stream::next_chunk;
use crate::providers::sse::SseDecoder;
use crate::providers::types::Protocol;
use crate::providers::url::{chat_endpoint, normalize_base_url};

pub(crate) const COMPACT_MARKER: &str = "__compact_summary__";
// Dikirim ke model SEBAGAI TEKS PROMPT (bahasa Inggris + Indonesia) â€” sengaja bukan string UI.
const SUMMARY_HEADER: &str = "[Ringkasan percakapan sebelumnya â€” konteks yang perlu kamu ingat]";

const SUMMARY_SYSTEM: &str = "Kamu merangkum percakapan antara pengguna dan asisten AI (HomeGPT) agar percakapan bisa dilanjutkan di sesi baru. \
Tulis ringkasan yang padat dan faktual dalam bahasa yang sama dengan percakapan. Jangan menambah informasi baru. \
Gunakan struktur markdown berikut (lewati bagian yang tidak relevan):\n\n\
## Tujuan pengguna\nApa yang sedang dikerjakan/dicari pengguna.\n\n\
## Keputusan & fakta penting\nHal yang sudah disepakati, nama file/path, perintah, nilai konfigurasi, error.\n\n\
## File & perubahan\nDaftar file yang dibaca/dibuat/diubah/dihapus beserta apa yang terjadi padanya.\n\n\
## Tugas belum selesai\nLangkah yang diminta tetapi belum dikerjakan, atau ide berikutnya.\n\n\
## Preferensi & catatan\nGaya jawaban yang diminta pengguna, hal yang tidak boleh dilakukan.\n\n\
Sertakan detail konkret (path, nama fungsi, pesan error) yang diperlukan untuk melanjutkan. Maksimal ~800 kata.";

const MAP_SYSTEM: &str = "Kamu merangkum sebagian dari percakapan panjang antara pengguna dan asisten AI. \
Tulis ringkasan bagian ini secara padat: keputusan, fakta, file/path, perintah, error, tugas belum selesai, preferensi pengguna. \
Jangan menambah info baru. Maksimal ~300 kata.";

const REDUCE_SYSTEM: &str = "Berikut adalah beberapa ringkasan bagian dari satu percakapan panjang. Gabungkan menjadi satu ringkasan akhir \
dengan struktur: Tujuan pengguna, Keputusan & fakta penting, File & perubahan, Tugas belum selesai, Preferensi & catatan. \
Buang duplikasi, pertahankan detail konkret (path, nama, nilai, error). Maksimal ~800 kata.";

/// Susun transkrip mentah dari riwayat untuk dirangkum.
pub fn transcript_text(items: &[crate::chat::messages::HistoryItem]) -> String {
    let mut out = String::new();
    for item in items {
        match item {
            crate::chat::messages::HistoryItem::User { text } => {
                out.push_str("\n### Pengguna\n");
                out.push_str(text.trim());
                out.push('\n');
            }
            crate::chat::messages::HistoryItem::Assistant { text, tool_calls } => {
                out.push_str("\n### Asisten\n");
                if !text.trim().is_empty() {
                    out.push_str(text.trim());
                    out.push('\n');
                }
                for c in tool_calls {
                    out.push_str(&format!("[memanggil tool {} dengan argumen {}]\n", c.name, truncate(&c.arguments, 400)));
                }
            }
            crate::chat::messages::HistoryItem::Tool { name, content, .. } => {
                out.push_str(&format!("[hasil tool {}]: {}\n", name, truncate(content, 1200)));
            }
        }
    }
    out.trim().to_string()
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.trim().to_string();
    }
    let t: String = s.chars().take(max_chars).collect();
    format!("{}â€¦", t.trim_end())
}

/// Potong transkrip menjadi bagian-bagian yang masing-masing muat untuk satu panggilan
/// perangkum. Pemotongan diutamakan pada batas "### " (peran).
pub fn chunk_transcript(transcript: &str, max_chars: usize) -> Vec<String> {
    if transcript.chars().count() <= max_chars {
        return vec![transcript.to_string()];
    }
    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    for block in transcript.split("\n### ") {
        let block = if current.is_empty() && chunks.is_empty() { block.to_string() } else { format!("\n### {block}") };
        if current.chars().count() + block.chars().count() > max_chars && !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
        }
        if block.chars().count() > max_chars {
            // Blok tunggal sangat panjang: potong per karakter di batas kata.
            let mut piece = String::new();
            for word in block.split_inclusive(' ') {
                if piece.chars().count() + word.chars().count() > max_chars && !piece.is_empty() {
                    chunks.push(std::mem::take(&mut piece));
                }
                piece.push_str(word);
            }
            if !piece.is_empty() {
                current.push_str(&piece);
            }
        } else {
            current.push_str(&block);
        }
    }
    if !current.trim().is_empty() {
        chunks.push(current);
    }
    chunks
}

/// Satu panggilan model non-stream sederhana. `max_tokens` dibatasi pemanggil.
struct Summarizer<'a> {
    protocol: Protocol,
    base_url: String,
    api_key: &'a str,
    model_id: &'a str,
    model_pk: &'a str,
    context_window: i64,
    max_output: i64,
    http: &'a reqwest::Client,
}

impl<'a> Summarizer<'a> {
    fn usable_prompt_tokens(&self) -> i64 {
        (self.context_window - self.max_output).max(1000)
    }

    /// Panggil model untuk merangkum `system` + `user` dan kembalikan teksnya.
    fn complete(&self, system: &str, user: &str) -> AppResult<String> {
        let messages = vec![ChatMessage::user(user)];
        let body = match self.protocol {
            Protocol::Openai => {
                let opts = RequestOptions {
                    use_max_completion_tokens: crate::providers::dialect::prefers_max_completion_tokens(self.model_id),
                    temperature: None,
                };
                build_openai_body(Some(system), self.model_id, &messages, &[], self.max_output, false, &opts)
            }
            Protocol::Anthropic => build_anthropic_body(Some(system), self.model_id, &messages, &[], self.max_output, false, &RequestOptions::default()),
        };
        let url = chat_endpoint(self.protocol, &self.base_url);
        let headers = auth_headers(self.protocol, self.api_key)?;

        let cancel = std::sync::atomic::AtomicBool::new(false);
        let text: String = tauri::async_runtime::block_on(async {
            let mut resp = self
                .http
                .post(&url)
                .headers(headers)
                .timeout(std::time::Duration::from_secs(180))
                .json(&body)
                .send()
                .await
                .map_err(|e| AppError::network(format!("Gagal menghubungi provider saat merangkum: {e}")))?;
            let status = resp.status();
            if !status.is_success() {
                let raw = resp.text().await.unwrap_or_default();
                return Err(status_error(status, &raw));
            }
            // Provider bisa membalas JSON biasa atau (walau stream=false) SSE; tangani keduanya.
            let ctype = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
            if ctype.contains("text/event-stream") {
                let mut decoder = SseDecoder::new();
                let mut out = String::new();
                while let Some(chunk) = next_chunk(&mut resp, &cancel).await? {
                    for ev in decoder.push(&chunk) {
                        if ev.data.trim() == "[DONE]" {
                            return Ok(out);
                        }
                        if let Ok(v) = serde_json::from_str::<Value>(&ev.data) {
                            collect_stream_text(self.protocol, &v, &mut out);
                        }
                    }
                }
                Ok(out)
            } else {
                let raw = resp.text().await.map_err(|e| AppError::network(format!("Gagal membaca balasan provider: {e}")))?;
                let v: Value = serde_json::from_str(&raw).map_err(|_| AppError::new("provider", "Balasan provider saat merangkum bukan JSON."))?;
                Ok(extract_nonstream_text(self.protocol, &v))
            }
        })?;

        if text.trim().is_empty() {
            return Err(AppError::new("provider", "Model tidak mengembalikan ringkasan."));
        }
        // Catat pemakaian token aktual untuk kalibrasi model (walau sintetis, ini panggilan nyata).
        let _ = self.model_pk;
        Ok(text.trim().to_string())
    }
}

fn collect_stream_text(protocol: Protocol, v: &Value, out: &mut String) {
    match protocol {
        Protocol::Openai => {
            if let Some(t) = v.pointer("/choices/0/delta/content").and_then(|c| c.as_str()) {
                out.push_str(t);
            }
        }
        Protocol::Anthropic => {
            if let Some(t) = v.pointer("/delta/text").and_then(|c| c.as_str()) {
                out.push_str(t);
            }
        }
    }
}

fn extract_nonstream_text(protocol: Protocol, v: &Value) -> String {
    match protocol {
        Protocol::Openai => v.pointer("/choices/0/message/content").and_then(|c| c.as_str()).unwrap_or("").to_string(),
        Protocol::Anthropic => v
            .get("content")
            .and_then(|c| c.as_array())
            .map(|blocks| {
                blocks
                    .iter()
                    .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
                    .collect::<Vec<_>>()
                    .join("")
            })
            .unwrap_or_default(),
    }
}

/// Hasil compact: id sesi baru dan token ringkasan.
#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CompactResult {
    pub old_session_id: String,
    pub new_session_id: String,
    pub summary_tokens: i64,
    pub steps: u32,
}

/// Jalankan compact penuh untuk satu sesi. Sinkron & memblokir; panggil dari command async/thread.
pub fn run_compact(app: &AppHandle, db: &Db, http: &reqwest::Client, session_id: &str) -> AppResult<CompactResult> {
    let result = run_compact_core(db, http, session_id)?;
    let _ = app.emit(
        "session:compacted",
        json!({
            "oldSessionId": result.old_session_id,
            "newSessionId": result.new_session_id,
            "summaryTokens": result.summary_tokens,
            "steps": result.steps
        }),
    );
    Ok(result)
}

/// Inti compact tanpa event (bisa diuji tanpa AppHandle).
pub fn run_compact_core(db: &Db, http: &reqwest::Client, session_id: &str) -> AppResult<CompactResult> {
    let session = db.with(|conn| store::get_session(conn, session_id))?;
    if session.status != "active" {
        return Err(AppError::validation("Sesi ini sudah diarsipkan."));
    }
    let fallback_pk = crate::chat::resolve::first_default_model_pk(db)?;
    let model_pk = session
        .model_id
        .clone()
        .or(fallback_pk)
        .ok_or_else(|| AppError::validation("Belum ada model untuk merangkum."))?;
    let resolved = resolve_model(db, &model_pk)?;
    let base_url = normalize_base_url(resolved.protocol, &resolved.base_url)?;

    let history = db.with(|conn| load_history(conn, session_id))?;
    // Konteks awal sesi lanjutan (kalau ada) tidak perlu ikut dirangkum ulang.
    let mut transcript = transcript_text(&history);
    if let Some(rest) = strip_previous_summary(&transcript) {
        transcript = rest;
    }
    if transcript.trim().is_empty() {
        return Err(AppError::validation("Belum ada isi percakapan yang bisa dirangkum."));
    }

    let context_window = resolved.model.context_window.max(2000);
    let max_output = resolved.model.max_output.clamp(512, 4096).min(context_window / 3);
    let summarizer = Summarizer {
        protocol: resolved.protocol,
        base_url: base_url.clone(),
        api_key: &resolved.api_key,
        model_id: &resolved.model.model_id,
        model_pk: &model_pk,
        context_window,
        max_output,
        http,
    };

    // Berapa karakter yang aman untuk satu panggilan perangkum?
    let usable_tokens = summarizer.usable_prompt_tokens();
    let system_tokens = estimate_text(MAP_SYSTEM) + 24;
    let max_chars = ((usable_tokens - system_tokens) as f64 * 3.2).max(4000.0) as usize;

    let chunks = chunk_transcript(&transcript, max_chars);
    let mut steps = 0u32;
    let summary = if chunks.len() == 1 {
        steps += 1;
        summarizer.complete(SUMMARY_SYSTEM, &chunks[0])?
    } else {
        // Map: rangkum tiap potong.
        let mut partials: Vec<String> = Vec::with_capacity(chunks.len());
        for (i, chunk) in chunks.iter().enumerate() {
            steps += 1;
            let user = format!("Ringkasan bagian {}/{} dari percakapan:\n\n{}", i + 1, chunks.len(), chunk);
            partials.push(summarizer.complete(MAP_SYSTEM, &user)?);
        }
        // Reduce: gabungkan. Bila hasil gabungan masih terlalu panjang, ulangi sekali lagi.
        let mut merged = partials.join("\n\n---\n\n");
        let mut guard = 0;
        loop {
            steps += 1;
            let user = format!("Gabungkan ringkasan bagian berikut menjadi satu ringkasan akhir:\n\n{}", merged);
            let out = summarizer.complete(REDUCE_SYSTEM, &user)?;
            let too_long = (out.chars().count() as i64) > max_chars as i64;
            merged = out;
            guard += 1;
            if !too_long || guard >= 2 || merged.chars().count() < 200 {
                break;
            }
            // Terlalu panjang: potong dan rangkum lagi satu kali.
            let again = chunk_transcript(&merged, max_chars);
            let mut more = Vec::new();
            for c in again {
                steps += 1;
                more.push(summarizer.complete(REDUCE_SYSTEM, &c)?);
            }
            merged = more.join("\n\n---\n\n");
        }
        merged
    };

    let summary_tokens = estimate_text(&summary) + 24;
    let old_title = session.title.clone();
    let new_title = format!("{} (lanjutan)", old_title.chars().take(60).collect::<String>());
    let summary_body = format!("{}\n\n{}", crate::chat::compact::summary_header(), summary);

    // Buat sesi baru + pindahkan tautan. Semua dalam satu transaksi.
    let new_session_id = uuid::Uuid::new_v4().to_string();
    let now = crate::db::now_iso();
    db.with(|conn| -> AppResult<()> {
        conn.execute_batch("BEGIN;")?;
        let result = (|| -> AppResult<()> {
            conn.execute(
                "INSERT INTO sessions (id, title, model_id, status, parent_session_id, created_at, updated_at, compact_summary_tokens, work_dir)
                 VALUES (?1, ?2, ?3, 'active', ?4, ?5, ?5, ?6, (SELECT work_dir FROM sessions WHERE id = ?4))",
                params![new_session_id, new_title, model_pk, session_id, now, summary_tokens],
            )?;
            // Pesan pertama: konteks ringkasan (role user agar kompatibel dengan kedua API).
            let msg_id = uuid::Uuid::new_v4().to_string();
            conn.execute(
                "INSERT INTO messages (id, session_id, role, created_at) VALUES (?1, ?2, 'user', ?3)",
                params![msg_id, new_session_id, now],
            )?;
            conn.execute(
                "INSERT INTO parts (id, message_id, seq, kind, content, tool_name, tool_status, created_at)
                 VALUES (?1, ?2, 0, 'text', ?3, ?4, 'compact', ?5)",
                params![uuid::Uuid::new_v4().to_string(), msg_id, summary_body, COMPACT_MARKER, now],
            )?;
            // Sesi lama diarsipkan dan ditautkan ke sesi baru.
            conn.execute(
                "UPDATE sessions SET status = 'archived', compacted_into = ?1, updated_at = ?2 WHERE id = ?3",
                params![new_session_id, now, session_id],
            )?;
            Ok(())
        })();
        match result {
            Ok(()) => {
                conn.execute_batch("COMMIT;")?;
                Ok(())
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    })?;

    Ok(CompactResult {
        old_session_id: session_id.to_string(),
        new_session_id,
        summary_tokens,
        steps,
    })
}

/// Header blok konteks ringkasan (dipakai runner/compact; lihat SUMMARY_HEADER).
pub fn summary_header() -> &'static str {
    SUMMARY_HEADER
}

/// Buang konteks ringkasan dari sesi sebelumnya di awal transkrip (tidak ikut dirangkum ulang).
fn strip_previous_summary(transcript: &str) -> Option<String> {
    let header_pos = transcript.find(SUMMARY_HEADER)?;
    // Konteks ringkasan selalu blok pertama (diawali "### Pengguna\n"). Cari blok peran berikutnya.
    let rest = &transcript[header_pos..];
    match rest.find("\n### ") {
        Some(i) => Some(rest[i..].trim().to_string()),
        None => None,
    }
}

/// Apakah pesan pertama sesi ini adalah konteks ringkasan compact.
#[allow(dead_code)]
pub fn is_compact_summary_part(tool_name: Option<&str>, tool_status: Option<&str>) -> bool {
    tool_name == Some(COMPACT_MARKER) || tool_status == Some("compact")
}

/* --------------------------- Estimasi panggilan perangkum --------------------------- */

/// Estimasi token prompt untuk satu panggilan perangkum (untuk kalibrasi).
#[allow(dead_code)]
pub fn raw_estimate_for(encoding: crate::chat::tokens::Encoding, system: &str, user: &str) -> i64 {
    estimate_prompt_raw(encoding, Some(system), &[ChatMessage::user(user)], &[])
}

/// Apakah sesi sudah penuh menurut hitungan terakhir (dipakai command compact untuk info).
#[allow(dead_code)]
pub fn status_from_conn(conn: &rusqlite::Connection, session_id: &str, model_pk: Option<&str>, work_dir: &str) -> Option<ContextStatus> {
    let _ = load_calibration(conn, model_pk.unwrap_or(""));
    crate::chat::context::session_context(conn, session_id, model_pk, work_dir)
}

#[allow(dead_code)]
fn _keep(_: fn(&str) -> crate::chat::tokens::Encoding) {
    let _ = encoding_for_model;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::messages::HistoryItem;
    use crate::providers::chat_types::ToolCall;

    fn sample_history() -> Vec<HistoryItem> {
        vec![
            HistoryItem::User { text: "Tolong buat file laporan.md di folder kerja".into() },
            HistoryItem::Assistant {
                text: "Saya buat filenya.".into(),
                tool_calls: vec![ToolCall { id: "c1".into(), name: "write_file".into(), arguments: r#"{"path":"laporan.md","content":"..."}"#.into() }],
            },
            HistoryItem::Tool { call_id: "c1".into(), name: "write_file".into(), content: "File dibuat: laporan.md".into() },
            HistoryItem::Assistant { text: "Selesai. File laporan.md sudah dibuat.".into(), tool_calls: vec![] },
        ]
    }

    #[test]
    fn transcript_includes_roles_and_tools() {
        let t = transcript_text(&sample_history());
        assert!(t.contains("### Pengguna\nTolong buat file laporan.md"));
        assert!(t.contains("### Asisten\nSaya buat filenya."));
        assert!(t.contains("[memanggil tool write_file"));
        assert!(t.contains("[hasil tool write_file]: File dibuat: laporan.md"));
        assert!(t.contains("Selesai. File laporan.md sudah dibuat."));
    }

    #[test]
    fn chunking_respects_limits_and_prefers_role_boundaries() {
        let h = sample_history();
        let t = transcript_text(&h);
        // Cukup kecil â†’ satu potong
        assert_eq!(chunk_transcript(&t, 10_000).len(), 1);
        // Batas kecil â†’ beberapa potong, semua di bawah batas (plus toleransi blok)
        let chunks = chunk_transcript(&t, 120);
        assert!(chunks.len() > 1, "harus terpotong");
        let joined = chunks.join("");
        assert!(joined.contains("Tolong buat file laporan.md"));
        assert!(joined.contains("Selesai. File laporan.md sudah dibuat."));
        for c in &chunks {
            assert!(!c.trim().is_empty());
        }
        // Blok tunggal super panjang tanpa "###" tetap terpotong
        let long = "kata ".repeat(5_000);
        let chunks2 = chunk_transcript(&long, 1000);
        assert!(chunks2.len() > 10);
        for c in chunks2 {
            assert!(c.chars().count() <= 1010);
        }
    }

    #[test]
    fn previous_summary_is_stripped() {
        let body = format!("{}\n\n## Tujuan pengguna\nBuat laporan\n\n### Pengguna\nlanjutkan", SUMMARY_HEADER);
        let t = format!("### Pengguna\n{}", body);
        let stripped = strip_previous_summary(&t).expect("ada sisa");
        assert!(stripped.starts_with("### Pengguna\nlanjutkan"));
        assert!(!stripped.contains("Tujuan pengguna"));
        // Tanpa header â†’ None
        assert!(strip_previous_summary("### Pengguna\nhalo").is_none());
    }

    #[test]
    fn compact_markers() {
        assert!(is_compact_summary_part(Some(COMPACT_MARKER), None));
        assert!(is_compact_summary_part(None, Some("compact")));
        assert!(!is_compact_summary_part(Some("read_file"), Some("ok")));
    }
}

