//! Command chat: sesi, pesan, kirim, stop, regenerate, edit, approval tool, aktivitas, todos.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::chat::resolve::first_default_model_pk;
use crate::chat::tokens::ContextStatus;
use crate::chat::runner::{run_turn, ApprovalState, ChatRuntime, TurnDeps};
use crate::chat::store::{self as store, MessageDto, SessionDto};

use rusqlite::OptionalExtension;
use crate::commands::HttpState;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::tools::activity::{self, ActivityDto};
use crate::tools::shell::{kill_processes_for_session, ProcessRegistry};
use crate::tools::todos::{self, TodoItem};

#[derive(Clone)]
pub struct Approvals(pub Arc<ApprovalState>);

impl Default for Approvals {
    fn default() -> Self {
        Self(Arc::new(ApprovalState::default()))
    }
}

pub struct Processes(pub ProcessRegistry);

impl Default for Processes {
    fn default() -> Self {
        Self(ProcessRegistry::default())
    }
}

/* --------------------------------- Sesi ---------------------------------- */

#[tauri::command]
pub async fn sessions_list(db: State<'_, Db>) -> AppResult<Vec<SessionDto>> {
    db.with(|conn| store::list_sessions(conn))
}

#[tauri::command]
pub async fn session_create(db: State<'_, Db>, title: Option<String>, work_dir: Option<String>) -> AppResult<SessionDto> {
    // Ambil default di luar db.with: Mutex SQLite tidak reentrant.
    let default_pk = first_default_model_pk(&db)?;
    let fallback_work_dir = work_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| Some(default_work_dir(&db)));
    db.with(|conn| {
        let mut s = store::create_session(conn, title.as_deref(), fallback_work_dir.as_deref())?;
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
pub async fn session_delete(
    db: State<'_, Db>,
    processes: State<'_, Processes>,
    runtime: State<'_, ChatRuntime>,
    id: String,
) -> AppResult<()> {
    // Hentikan stream & proses latar milik sesi sebelum datanya dihapus.
    runtime.cancel(&id);
    kill_processes_for_session(&processes.0, &id);
    db.with(|conn| store::delete_session(conn, &id))
}

#[tauri::command]
pub async fn session_set_model(db: State<'_, Db>, id: String, model_id: String) -> AppResult<SessionDto> {
    db.with(|conn| {
        let exists: i64 = conn.query_row("SELECT COUNT(*) FROM models WHERE id = ?1", rusqlite::params![model_id], |r| r.get(0))?;
        if exists == 0 {
            return Err(AppError::not_found("Model tidak ditemukan."));
        }
        store::set_session_model(conn, &id, &model_id)
    })
}

#[tauri::command]
pub async fn session_set_work_dir(db: State<'_, Db>, id: String, work_dir: Option<String>) -> AppResult<SessionDto> {
    db.with(|conn| store::set_session_work_dir(conn, &id, work_dir.as_deref()))
}

#[tauri::command]
pub async fn messages_list(db: State<'_, Db>, session_id: String) -> AppResult<Vec<MessageDto>> {
    db.with(|conn| store::list_messages(conn, &session_id))
}

#[tauri::command]
pub async fn message_feedback(db: State<'_, Db>, message_id: String, value: i64, note: Option<String>) -> AppResult<()> {
    let note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    db.with(|conn| store::set_feedback_with_note(conn, &message_id, value, note.as_deref()))
}

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct EvalAck {
    pub profile_changed: bool,
    pub memories_saved: usize,
    pub profile_reason: Option<String>,
    pub saved_memory_contents: Vec<String>,
    pub feedback_count: usize,
}

/// Evaluasi pola dari umpan balik pengguna: model boleh memperbarui profil / menyimpan memori.
/// Berjalan di thread terpisah (satu panggilan model non-stream); UI memanggil tanpa menunggu.
#[tauri::command]
pub async fn feedback_evaluate(
    app: AppHandle,
    http: State<'_, HttpState>,
    session_id: Option<String>,
) -> AppResult<EvalAck> {
    let client = http.client()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let appc = app.clone();
    let sid = session_id.clone();
    std::thread::spawn(move || {
        let db_state = appc.state::<Db>();
        let result = crate::memory::eval::run_feedback_eval(&db_state, &client, sid.as_deref());
        let _ = tx.send(result);
    });
    let r = rx.recv().map_err(|_| AppError::new("internal", "Evaluasi umpan balik berhenti tanpa hasil."))??;
    if r.profile_changed || r.memories_saved > 0 {
        let _ = app.emit(
            "memory:changed",
            serde_json::json!({"profileChanged": r.profile_changed, "memoriesSaved": r.memories_saved, "reason": r.profile_reason}),
        );
    }
    Ok(EvalAck {
        profile_changed: r.profile_changed,
        memories_saved: r.memories_saved,
        profile_reason: r.profile_reason,
        saved_memory_contents: r.saved_memory_contents,
        feedback_count: r.feedback_count,
    })
}

#[tauri::command]
pub async fn session_todos(db: State<'_, Db>, session_id: String) -> AppResult<Vec<TodoItem>> {
    Ok(todos::load_todos(&db, &session_id))
}

/* ------------------------------ Konteks & compact ----------------------------- */

fn default_work_dir(db: &Db) -> String {
    db.with(|conn| {
        let v: Option<String> = conn
            .query_row("SELECT value FROM settings WHERE key = 'work_dir'", [], |r| r.get(0))
            .ok();
        Ok(v)
    })
    .ok()
    .flatten()
    .filter(|s| !s.trim().is_empty())
    .unwrap_or_else(|| dirs::home_dir().map(|h| h.to_string_lossy().to_string()).unwrap_or_else(|| ".".into()))
}

/// Status konteks sesi (meter di header chat). Dihitung ulang dari DB setiap kali diminta.
#[tauri::command]
pub async fn context_get(db: State<'_, Db>, session_id: String) -> AppResult<Option<ContextStatus>> {
    db.with(|conn| {
        let row: Option<(Option<String>, Option<String>)> = conn
            .query_row("SELECT model_id, work_dir FROM sessions WHERE id = ?1", rusqlite::params![session_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let (model_pk, session_work_dir) = row.unwrap_or((None, None));
        let work_dir = session_work_dir
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| default_work_dir(&db));
        Ok(crate::chat::context::session_context(conn, &session_id, model_pk.as_deref(), &work_dir))
    })
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CompactAck {
    pub old_session_id: String,
    pub new_session_id: String,
    pub summary_tokens: i64,
    pub steps: u32,
}

/// Rangkum sesi ini lalu buka sesi lanjutan otomatis. Ditolak bila giliran lain sedang berjalan.
#[tauri::command]
pub async fn compact_run(
    app: AppHandle,
    runtime: State<'_, ChatRuntime>,
    http: State<'_, HttpState>,
    session_id: String,
) -> AppResult<CompactAck> {
    if runtime.is_running(&session_id) {
        return Err(AppError::new("busy", "Tunggu jawaban selesai atau hentikan dulu sebelum compact."));
    }
    let client = http.client()?;
    // Rangkuman bisa beberapa panggilan model; jalankan di thread terpisah dan tunggu hasilnya.
    let (tx, rx) = std::sync::mpsc::channel();
    let appc = app.clone();
    let sid = session_id.clone();
    std::thread::spawn(move || {
        let db_state = appc.state::<Db>();
        let result = crate::chat::compact::run_compact(&appc, &db_state, &client, &sid);
        let _ = tx.send(result);
    });
    let result = rx
        .recv()
        .map_err(|_| AppError::new("internal", "Compact berhenti tanpa hasil."))??;
    // Siapkan event: start dipancarkan command. Saat compact selesai, `session:compacted` membawa UI ke sesi baru.
    let result = CompactAck {
        old_session_id: result.old_session_id,
        new_session_id: result.new_session_id,
        summary_tokens: result.summary_tokens,
        steps: result.steps,
    };
    Ok(result)
}

/* ------------------------------ Jalankan giliran ----------------------------- */

/// Hentikan giliran berjalan untuk sesi ini (stream HTTP + proses terminal + approval).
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
        let processes = app.state::<Processes>();
        let approvals = app.state::<Approvals>();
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
        let confirm_dangerous = db
            .with(|conn| {
                let v: Option<String> = conn
                    .query_row("SELECT value FROM settings WHERE key = 'confirm_dangerous'", [], |r| r.get(0))
                    .ok();
                Ok(v)
            })
            .ok()
            .flatten()
            .map(|v| v == "1" || v == "true")
            .unwrap_or(false);

        let deps = TurnDeps {
            app: &app,
            db: &db,
            http: &client,
            processes: &processes.0,
            approvals: approvals.0.clone(),
            confirm_dangerous,
        };
        let _ = run_turn(&deps, &runtime, &session_id, &assistant_message_id, cancel);
    });
}

/// Kirim pesan user (atau kosongkan `text` + isi `regenerateFrom`), lalu mulai giliran di latar.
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

    let model_pk = match &session.model_id {
        Some(m) => m.clone(),
        None => first_default_model_pk(&db)?.ok_or_else(|| AppError::validation("Belum ada model. Tambahkan provider dulu."))?,
    };

    let mut user_message_id: Option<String> = None;
    let assistant_message_id = uuid::Uuid::new_v4().to_string();

    db.with(|conn| -> AppResult<()> {
        if let Some(regen_id) = &input.regenerate_from {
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

/* -------------------------------- Approval -------------------------------- */

/// Jawaban pengguna atas permintaan izin tool (event `tool:approve`).
#[tauri::command]
pub async fn tool_approve(approvals: State<'_, Approvals>, request_id: String, approved: bool) -> AppResult<bool> {
    Ok(approvals.0.resolve(&request_id, approved))
}

/* -------------------------------- Aktivitas ------------------------------- */

#[tauri::command]
pub async fn activity_list(
    db: State<'_, Db>,
    session_id: Option<String>,
    tool: Option<String>,
    limit: Option<i64>,
) -> AppResult<Vec<ActivityDto>> {
    activity::list_activity(&db, session_id.as_deref(), tool.as_deref(), limit.unwrap_or(200))
}

#[tauri::command]
pub async fn activity_clear(db: State<'_, Db>) -> AppResult<()> {
    activity::clear_activity(&db)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityMeta {
    pub tools: Vec<String>,
}

#[tauri::command]
pub async fn activity_tools(db: State<'_, Db>) -> AppResult<ActivityMeta> {
    Ok(ActivityMeta { tools: activity::distinct_tools(&db)? })
}
