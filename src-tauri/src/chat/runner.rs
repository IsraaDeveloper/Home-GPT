//! Agent loop untuk M2 (tanpa tool): kirim pesan user, stream jawaban, simpan transkrip.
//! Event yang dipancarkan (lihat events.rs): chat:start, chat:delta, chat:reasoning, chat:done, chat:error.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::{AppHandle, Emitter};

use crate::chat::resolve::resolve_model;
use crate::chat::store as store;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::providers::chat_types::StreamSink;
use crate::providers::stream::{stream_chat, StreamRequest};
use crate::providers::url::normalize_base_url;

pub const SYSTEM_PROMPT: &str = "Kamu adalah HomeGPT, asisten AI di aplikasi desktop milik pengguna. \
Jawab dengan bahasa yang sama seperti yang dipakai pengguna. Gunakan Markdown bila membantu \
(daftar, tabel, blok kode dengan nama bahasa). Jujur bila tidak tahu, jangan mengarang fakta \
tentang file atau lingkungan pengguna. Kamu belum punya akses ke file atau terminal di versi ini.";

/// Penampung flag pembatalan per sesi. Satu sesi hanya boleh punya satu stream berjalan.
#[derive(Default, Clone)]
pub struct ChatRuntime(pub Arc<std::sync::Mutex<HashMap<String, Arc<AtomicBool>>>>);

impl ChatRuntime {
    pub fn register(&self, session_id: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut map) = self.0.lock() {
            map.insert(session_id.to_string(), flag.clone());
        }
        flag
    }

    pub fn cancel(&self, session_id: &str) -> bool {
        if let Ok(map) = self.0.lock() {
            if let Some(flag) = map.get(session_id) {
                flag.store(true, Ordering::Relaxed);
                return true;
            }
        }
        false
    }

    pub fn is_running(&self, session_id: &str) -> bool {
        self.0.lock().map(|m| m.contains_key(session_id)).unwrap_or(false)
    }

    pub fn finish(&self, session_id: &str) {
        if let Ok(mut map) = self.0.lock() {
            map.remove(session_id);
        }
    }
}

/// Emitor event ke jendela utama.
pub struct EmitterSink {
    app: AppHandle,
    session_id: String,
    message_id: String,
}

impl StreamSink for EmitterSink {
    fn text(&self, delta: &str) {
        let _ = self.app.emit(
            "chat:delta",
            serde_json::json!({"sessionId": self.session_id, "messageId": self.message_id, "text": delta}),
        );
    }
    fn reasoning(&self, delta: &str) {
        let _ = self.app.emit(
            "chat:reasoning",
            serde_json::json!({"sessionId": self.session_id, "messageId": self.message_id, "text": delta}),
        );
    }
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ChatDone {
    pub session_id: String,
    pub message_id: String,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cancelled: bool,
    pub finish_reason: Option<String>,
}

/// Jalankan satu giliran assistant. Mengembalikan id pesan assistant.
/// Fungsi sinkron yang memblokir thread pemanggil (dipanggil dari thread terpisah di command).
pub fn run_turn(
    app: &AppHandle,
    db: &Db,
    runtime: &ChatRuntime,
    http: &reqwest::Client,
    session_id: &str,
    assistant_message_id: &str,
    cancel: Arc<AtomicBool>,
) -> AppResult<ChatDone> {
    let result = run_turn_inner(app, db, http, session_id, assistant_message_id, cancel.clone());
    runtime.finish(session_id);
    result
}

fn run_turn_inner(
    app: &AppHandle,
    db: &Db,
    http: &reqwest::Client,
    session_id: &str,
    assistant_message_id: &str,
    cancel: Arc<AtomicBool>,
) -> AppResult<ChatDone> {
    // Tentukan model: model sesi, fallback default global.
    // Ambil default di luar db.with (Mutex SQLite tidak reentrant).
    let fallback_pk = crate::chat::resolve::first_default_model_pk(db)?;
    let (session, model_pk) = db.with(|conn| {
        let session = store::get_session(conn, session_id)?;
        let model_pk = match &session.model_id {
            Some(m) => m.clone(),
            None => fallback_pk
                .clone()
                .ok_or_else(|| AppError::validation("Belum ada model. Tambahkan provider terlebih dahulu."))?,
        };
        Ok((session, model_pk))
    })?;
    if session.status != "active" {
        return Err(AppError::validation("Sesi ini sudah diarsipkan dan tidak bisa menerima pesan baru."));
    }
    let resolved = resolve_model(db, &model_pk)?;
    let base_url = normalize_base_url(resolved.protocol, &resolved.base_url)?;

    let history = db.with(|conn| store::history_for_provider(conn, session_id))?;
    if history.is_empty() {
        return Err(AppError::validation("Tidak ada pesan untuk dikirim."));
    }
    let max_output = resolved.model.max_output.clamp(1, 32_768);

    let req = StreamRequest {
        protocol: resolved.protocol,
        base_url: &base_url,
        api_key: &resolved.api_key,
        model_id: &resolved.model.model_id,
        system: Some(SYSTEM_PROMPT),
        messages: &history,
        tools: &[],
        max_output,
    };
    let sink = EmitterSink {
        app: app.clone(),
        session_id: session_id.to_string(),
        message_id: assistant_message_id.to_string(),
    };

    // Request HTTP berjalan di runtime tokio milik thread worker (lihat commands::chat_send).
    let completion = tauri::async_runtime::block_on(stream_chat(http, &req, &sink, &cancel));

    match completion {
        Ok(c) => {
            // Simpan hasil (sebagian bila dibatalkan).
            db.with(|conn| -> AppResult<()> {
                if !c.reasoning.is_empty() {
                    store::append_part(conn, assistant_message_id, "reasoning", &c.reasoning, None, None, None)?;
                }
                if !c.text.is_empty() || c.reasoning.is_empty() {
                    store::append_part(conn, assistant_message_id, "text", &c.text, None, None, None)?;
                }
                store::finish_assistant_message(conn, assistant_message_id, c.input_tokens, c.output_tokens)?;
                store::touch_session(conn, session_id)?;
                Ok(())
            })?;
            let done = ChatDone {
                session_id: session_id.to_string(),
                message_id: assistant_message_id.to_string(),
                input_tokens: c.input_tokens,
                output_tokens: c.output_tokens,
                cancelled: c.cancelled,
                finish_reason: c.finish_reason.clone(),
            };
            let _ = app.emit("chat:done", &done);
            Ok(done)
        }
        Err(e) => {
            // Hapus placeholder assistant yang kosong supaya transkrip tetap bersih.
            let _ = db.with(|conn| -> AppResult<()> {
                let has_parts: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM parts WHERE message_id = ?1",
                    params![assistant_message_id],
                    |r| r.get(0),
                )?;
                if has_parts == 0 {
                    conn.execute("DELETE FROM messages WHERE id = ?1", params![assistant_message_id])?;
                } else {
                    store::touch_session(conn, session_id)?;
                }
                Ok(())
            });
            let _ = app.emit(
                "chat:error",
                serde_json::json!({
                    "sessionId": session_id,
                    "messageId": assistant_message_id,
                    "code": e.code,
                    "message": e.message,
                    "retryable": matches!(e.code.as_str(), "network" | "rate_limit" | "provider"),
                }),
            );
            Err(e)
        }
    }
}

use rusqlite::params;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_register_cancel_finish() {
        let rt = ChatRuntime::default();
        let flag = rt.register("s1");
        assert!(rt.is_running("s1"));
        assert!(!flag.load(Ordering::Relaxed));
        assert!(rt.cancel("s1"));
        assert!(flag.load(Ordering::Relaxed));
        rt.finish("s1");
        assert!(!rt.is_running("s1"));
        assert!(!rt.cancel("tidak-ada"));
    }
}
