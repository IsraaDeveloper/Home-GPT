//! Command chat: sesi, pesan, kirim, stop, regenerate, edit.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::chat::resolve::first_default_model_pk;
use crate::chat::runner::{run_turn, ChatRuntime};
use crate::chat::store::{self as store, MessageDto, SessionDto};
use crate::commands::HttpState;
use crate::db::Db;
use crate::error::{AppError, AppResult};

#[tauri::command]
pub async fn sessions_list(db: State<'_, Db>) -> AppResult<Vec<SessionDto>> {
    db.with(|conn| store::list_sessions(conn))
}

#[tauri::command]
pub async fn session_create(db: State<'_, Db>, title: Option<String>) -> AppResult<SessionDto> {
    // Ambil default di luar db.with: Mutex SQLite tidak reentrant, memanggil db.with di dalam db.with akan deadlock.
    let default_pk = first_default_model_pk(&db)?;
    db.with(|conn| {
        let mut s = store::create_session(conn, title.as_deref())?;
        // Langsung ikat ke model default agar header chat tidak kosong.
        if let Some(pk) = default_pk {
            s = store::set_session_model(conn, &s.id, &pk)?;
        }
        Ok(s)
    })
}

#[tauri::command]
pub async fn session_rename(db: State<'_, Db>, id: String, title: String) -> AppResult<SessionDto> {
    db.with(|conn| store::rename_session(conn, &id, &title))
}

#[tauri::command]
pub async fn session_delete(db: State<'_, Db>, id: String) -> AppResult<()> {
    db.with(|conn| store::delete_session(conn, &id))
}

#[tauri::command]
pub async fn session_set_model(db: State<'_, Db>, id: String, model_id: String) -> AppResult<SessionDto> {
    db.with(|conn| {
        // Pastikan model ada sebelum diikat ke sesi.
        let exists: i64 = conn.query_row("SELECT COUNT(*) FROM models WHERE id = ?1", rusqlite::params![model_id], |r| r.get(0))?;
        if exists == 0 {
            return Err(AppError::not_found("Model tidak ditemukan."));
        }
        store::set_session_model(conn, &id, &model_id)
    })
}

#[tauri::command]
pub async fn messages_list(db: State<'_, Db>, session_id: String) -> AppResult<Vec<MessageDto>> {
    db.with(|conn| store::list_messages(conn, &session_id))
}

#[tauri::command]
pub async fn message_feedback(db: State<'_, Db>, message_id: String, value: i64) -> AppResult<()> {
    db.with(|conn| store::set_feedback(conn, &message_id, value))
}

/// Hentikan stream yang berjalan untuk sesi ini.
#[tauri::command]
pub async fn chat_stop(runtime: State<'_, ChatRuntime>, session_id: String) -> AppResult<bool> {
    Ok(runtime.cancel(&session_id))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendInput {
    pub session_id: String,
    #[serde(default)]
    pub text: String,
    /// Untuk regenerate: id pesan assistant yang akan diganti isinya.
    #[serde(default)]
    pub regenerate_from: Option<String>,
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SendAck {
    pub session_id: String,
    pub user_message_id: Option<String>,
    pub assistant_message_id: String,
}

fn spawn_turn(app: AppHandle, session_id: String, assistant_message_id: String, cancel: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let db = app.state::<Db>();
        let runtime = app.state::<ChatRuntime>();
        let http_state = app.state::<HttpState>();
        let client = match http_state.client() {
            Ok(c) => c,
            Err(e) => {
                let _ = app.emit(
                    "chat:error",
                    serde_json::json!({"sessionId": session_id, "messageId": assistant_message_id, "code": e.code, "message": e.message, "retryable": false}),
                );
                runtime.finish(&session_id);
                return;
            }
        };
        let _ = run_turn(&app, &db, &runtime, &client, &session_id, &assistant_message_id, cancel);
    });
}

/// Kirim pesan user (atau kosongkan `text` + isi `regenerateFrom`), lalu mulai stream di latar.
#[tauri::command]
pub async fn chat_send(
    app: AppHandle,
    db: State<'_, Db>,
    runtime: State<'_, ChatRuntime>,
    input: SendInput,
) -> AppResult<SendAck> {
    let session_id = input.session_id.clone();
    if runtime.is_running(&session_id) {
        return Err(AppError::new("busy", "Masih ada jawaban yang sedang ditulis di sesi ini."));
    }

    let text = input.text.trim().to_string();
    let session = db.with(|conn| store::get_session(conn, &session_id))?;
    if session.status != "active" {
        return Err(AppError::validation("Sesi ini sudah diarsipkan."));
    }

    // Tentukan model sesi (fallback default global) sebelum menyimpan apa pun.
    let model_pk = match &session.model_id {
        Some(m) => m.clone(),
        None => first_default_model_pk(&db)?.ok_or_else(|| AppError::validation("Belum ada model. Tambahkan provider dulu."))?,
    };

    let mut user_message_id: Option<String> = None;
    let assistant_message_id = uuid::Uuid::new_v4().to_string();

    db.with(|conn| -> AppResult<()> {
        if let Some(regen_id) = &input.regenerate_from {
            // Ganti pesan assistant tertentu: buang dia dan semua sesudahnya, lalu pakai riwayat sebelumnya.
            let role: Option<String> = conn
                .query_row(
                    "SELECT role FROM messages WHERE id = ?1 AND session_id = ?2",
                    rusqlite::params![regen_id, session_id],
                    |r| r.get(0),
                )
                .ok();
            if role.as_deref() != Some("assistant") {
                return Err(AppError::not_found("Pesan yang akan diulang tidak ditemukan."));
            }
            store::delete_messages_from(conn, &session_id, regen_id, true)?;
        } else {
            if text.is_empty() {
                return Err(AppError::validation("Pesan tidak boleh kosong."));
            }
            let uid = uuid::Uuid::new_v4().to_string();
            store::insert_message(conn, &session_id, "user", &uid)?;
            store::append_part(conn, &uid, "text", &text, None, None, None)?;
            user_message_id = Some(uid);

            // Judul otomatis dari pesan pertama.
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM messages WHERE session_id = ?1 AND role = 'user'",
                rusqlite::params![session_id],
                |r| r.get(0),
            )?;
            if count == 1 {
                store::rename_session(conn, &session_id, &store::auto_title(&text))?;
            }
        }
        if session.model_id.is_none() {
            store::set_session_model(conn, &session_id, &model_pk)?;
        }
        store::insert_message(conn, &session_id, "assistant", &assistant_message_id)?;
        store::touch_session(conn, &session_id)?;
        Ok(())
    })?;

    let cancel = runtime.register(&session_id);
    let _ = app.emit(
        "chat:start",
        serde_json::json!({
            "sessionId": session_id,
            "userMessageId": user_message_id,
            "assistantMessageId": assistant_message_id,
            "text": text,
        }),
    );
    spawn_turn(app.clone(), session_id.clone(), assistant_message_id.clone(), cancel);

    Ok(SendAck {
        session_id,
        user_message_id,
        assistant_message_id,
    })
}

/// Edit pesan user: ubah teksnya, hapus semua sesudahnya, lalu kirim ulang.
#[tauri::command]
pub async fn chat_edit_user(
    app: AppHandle,
    db: State<'_, Db>,
    runtime: State<'_, ChatRuntime>,
    session_id: String,
    message_id: String,
    text: String,
) -> AppResult<SendAck> {
    if runtime.is_running(&session_id) {
        return Err(AppError::new("busy", "Masih ada jawaban yang sedang ditulis di sesi ini."));
    }
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err(AppError::validation("Pesan tidak boleh kosong."));
    }
    let session = db.with(|conn| store::get_session(conn, &session_id))?;
    if session.status != "active" {
        return Err(AppError::validation("Sesi ini sudah diarsipkan."));
    }
    let model_pk = match &session.model_id {
        Some(m) => m.clone(),
        None => first_default_model_pk(&db)?.ok_or_else(|| AppError::validation("Belum ada model. Tambahkan provider dulu."))?,
    };
    let assistant_message_id = uuid::Uuid::new_v4().to_string();

    db.with(|conn| -> AppResult<()> {
        store::edit_user_message(conn, &session_id, &message_id, &text)?;
        if session.model_id.is_none() {
            store::set_session_model(conn, &session_id, &model_pk)?;
        }
        store::insert_message(conn, &session_id, "assistant", &assistant_message_id)?;
        store::touch_session(conn, &session_id)?;
        Ok(())
    })?;

    let cancel = runtime.register(&session_id);
    let _ = app.emit(
        "chat:start",
        serde_json::json!({
            "sessionId": session_id,
            "userMessageId": message_id,
            "assistantMessageId": assistant_message_id,
            "text": text,
            "edited": true,
        }),
    );
    spawn_turn(app.clone(), session_id.clone(), assistant_message_id.clone(), cancel);

    Ok(SendAck {
        session_id,
        user_message_id: Some(message_id),
        assistant_message_id,
    })
}
