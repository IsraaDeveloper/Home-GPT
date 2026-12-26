//! Status konteks per sesi: estimasi prompt request berikutnya, dibandingkan dengan
//! context window model. Dipakai UI (meter) dan runner (blokir saat penuh).

use rusqlite::{params, Connection, OptionalExtension};

use crate::chat::messages::load_history;
use crate::chat::tokens::{
    budget, effective_max_output, encoding_for_model, estimate_prompt_raw, load_calibration, prompt_for_tools,
    ContextStatus,
};
use crate::providers::chat_types::ChatMessage;

/// Hitung status konteks untuk sesi. `model_pk` adalah model sesi (fallback default global).
/// Mengembalikan `None` bila belum ada model.
pub fn session_context(conn: &Connection, session_id: &str, model_pk: Option<&str>, work_dir: &str) -> Option<ContextStatus> {
    let model_pk = match model_pk {
        Some(m) => m.to_string(),
        None => crate::chat::resolve::first_default_model_pk_conn(conn).ok().flatten()?,
    };
    let row: Option<(String, i64, i64)> = conn
        .query_row(
            "SELECT model_id, context_window, max_output FROM models WHERE id = ?1",
            params![model_pk],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .ok()
        .flatten();
    let (model_id, context_window, configured_max_output) = row?;

    let history = load_history(conn, session_id).ok()?;
    let mut messages: Vec<ChatMessage> = history.into_iter().map(Into::into).collect();
    let mut system = crate::chat::runner::system_prompt(work_dir);
    // Samakan dengan runner: profil/memori + guidance selalu ikut di system prompt.
    let (memory_block, _) = crate::memory::prompt_block(conn).unwrap_or_default();
    system.push_str(&memory_block);
    system.push_str(crate::memory::MEMORY_GUIDANCE);
    // Sesi hasil compact menyimpan ringkasan sebagai pesan pertama; runner memindahkannya ke system.
    let has_summary_head = crate::chat::store::session_has_compact_summary(conn, session_id).unwrap_or(false);
    if has_summary_head {
        if let Some(first) = messages.first() {
            system.push_str(&first.content);
            messages.remove(0);
        }
    }
    let tools = prompt_for_tools();

    let encoding = encoding_for_model(&model_id);
    let raw = estimate_prompt_raw(encoding, Some(&system), &messages, &tools);
    let cal = load_calibration(conn, &model_pk);
    let reserved_output = effective_max_output(context_window, configured_max_output);
    let b = budget(raw, cal, context_window, reserved_output);
    // `last_actual` dihitung di bawah; status dihitung setelahnya.

    // Token aktual dari provider pada pesan assistant terakhir di sesi ini (kalau ada).
    // Hanya dipakai sebagai lantai bila pesannya memang pesan TERAKHIR sesi (bukan sebelum tool dijalanin).
    let last_actual: Option<i64> = conn
        .query_row(
            "SELECT input_tokens FROM messages WHERE session_id = ?1 AND input_tokens IS NOT NULL ORDER BY created_at DESC, rowid DESC LIMIT 1",
            params![session_id],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    // Apakah pesan terakhir sesi adalah user (belum dijawab)? Token aktual terakhir sudah tidak
    // mencerminkan prompt berikutnya (sudah ada pesan baru). Hanya pakai actual saat pesan terakhir assistant.
    let last_role: Option<String> = conn
        .query_row(
            "SELECT role FROM messages WHERE session_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1",
            params![session_id],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    let actual_floor = if last_role.as_deref() == Some("assistant") { last_actual } else { None };

    let message_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM messages WHERE session_id = ?1", params![session_id], |r| r.get(0))
        .unwrap_or(0);
    let summary_tokens: Option<i64> = conn
        .query_row("SELECT compact_summary_tokens FROM sessions WHERE id = ?1", params![session_id], |r| r.get(0))
        .optional()
        .ok()
        .flatten();

    let used = b.calibrated_estimate.max(actual_floor.unwrap_or(0));
    // Persentase = (prompt + cadangan jawaban) / context window, karena itulah ruang yang benar-benar
    // terpakai oleh request berikutnya. 100% berarti tidak ada ruang lagi → diblokir.
    let percent = if context_window > 0 {
        (((used + reserved_output) as f64 / context_window as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    // Prompt berikutnya muat bila estimasi lokal muat DAN (bila ada lantai aktual) aktual + output masih muat.
    let fits_with_floor = actual_floor.map(|a| a + reserved_output <= context_window).unwrap_or(true);

    Some(ContextStatus {
        used,
        total: context_window,
        reserved_output,
        source: if actual_floor.map(|a| a >= b.calibrated_estimate).unwrap_or(false) { "usage".into() } else { "estimate".into() },
        blocked: !(b.fits && fits_with_floor),
        percent: (percent * 10.0).round() / 10.0,
        last_actual_input: last_actual,
        model_id: Some(model_pk),
        encoding: match encoding {
            crate::chat::tokens::Encoding::O200k => "o200k".into(),
            crate::chat::tokens::Encoding::Cl100k => "cl100k".into(),
            crate::chat::tokens::Encoding::Estimate => "estimate".into(),
        },
        message_count,
        summary_tokens,
    })
}

