use serde::{Deserialize, Serialize};
use tauri::State;

use crate::db::{now_iso, Db};
use crate::error::{AppError, AppResult};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportProviderModel {
    pub model_id: String,
    pub display_name: String,
    pub context_window: i64,
    pub max_output: i64,
    pub supports_vision: bool,
    pub is_default: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportProvider {
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub models: Vec<ExportProviderModel>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportPart {
    pub kind: String,
    pub content: String,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub tool_status: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportMessage {
    pub role: String,
    pub created_at: String,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub feedback: Option<i64>,
    pub feedback_note: Option<String>,
    pub parts: Vec<ExportPart>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportSession {
    pub title: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub work_dir: Option<String>,
    pub messages: Vec<ExportMessage>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportMemory {
    pub kind: String,
    pub content: String,
    pub pinned: bool,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportPayload {
    pub format: String,
    pub exported_at: String,
    pub app_version: String,
    pub providers: Vec<ExportProvider>,
    pub sessions: Vec<ExportSession>,
    pub memories: Vec<ExportMemory>,
    pub profile_body: String,
}

fn build_export(db: &Db) -> AppResult<ExportPayload> {
    db.with(|conn| {
        let mut p_stmt = conn.prepare(
            "SELECT id, name, protocol, base_url FROM providers ORDER BY created_at ASC, name COLLATE NOCASE ASC",
        )?;
        let providers_rows: Vec<(String, String, String, String)> = p_stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut providers = Vec::new();
        for (pid, name, protocol, base_url) in providers_rows {
            let mut m_stmt = conn.prepare(
                "SELECT model_id, display_name, context_window, max_output, supports_vision, is_default FROM models WHERE provider_id = ?1 ORDER BY created_at ASC",
            )?;
            let models = m_stmt
                .query_map([pid], |r| {
                    Ok(ExportProviderModel {
                        model_id: r.get(0)?,
                        display_name: r.get(1)?,
                        context_window: r.get(2)?,
                        max_output: r.get(3)?,
                        supports_vision: r.get::<_, i64>(4)? != 0,
                        is_default: r.get::<_, i64>(5)? != 0,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            providers.push(ExportProvider { name, protocol, base_url, models });
        }

        let mut s_stmt = conn.prepare(
            "SELECT id, title, status, created_at, updated_at, work_dir FROM sessions ORDER BY updated_at DESC",
        )?;
        let session_rows: Vec<(String, String, String, String, String, Option<String>)> = s_stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut sessions = Vec::new();
        for (sid, title, status, created_at, updated_at, work_dir) in session_rows {
            let mut m_stmt = conn.prepare(
                "SELECT id, role, created_at, input_tokens, output_tokens, feedback, feedback_note FROM messages WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
            )?;
            let msg_rows: Vec<(String, String, String, Option<i64>, Option<i64>, Option<i64>, Option<String>)> = m_stmt
                .query_map([sid.clone()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            let mut messages = Vec::new();
            for (mid, role, m_created, input_tokens, output_tokens, feedback, feedback_note) in msg_rows {
                let mut part_stmt = conn.prepare(
                    "SELECT kind, content, tool_call_id, tool_name, tool_status FROM parts WHERE message_id = ?1 ORDER BY seq ASC",
                )?;
                let parts = part_stmt
                    .query_map([mid], |r| {
                        Ok(ExportPart {
                            kind: r.get(0)?,
                            content: r.get(1)?,
                            tool_call_id: r.get(2)?,
                            tool_name: r.get(3)?,
                            tool_status: r.get(4)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                messages.push(ExportMessage { role, created_at: m_created, input_tokens, output_tokens, feedback, feedback_note, parts });
            }
            sessions.push(ExportSession { title, status, created_at, updated_at, work_dir, messages });
        }

        let mut mem_stmt = conn.prepare(
            "SELECT kind, content, pinned, source, created_at, updated_at FROM memories ORDER BY pinned DESC, updated_at DESC",
        )?;
        let memories = mem_stmt
            .query_map([], |r| {
                Ok(ExportMemory {
                    kind: r.get(0)?,
                    content: r.get(1)?,
                    pinned: r.get::<_, i64>(2)? != 0,
                    source: r.get(3)?,
                    created_at: r.get(4)?,
                    updated_at: r.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let profile_body: String = conn
            .query_row("SELECT body FROM profile WHERE id = 1", [], |r| r.get(0))
            .unwrap_or_default();

        Ok(ExportPayload {
            format: "homegpt-export-v1".into(),
            exported_at: now_iso(),
            app_version: env!("CARGO_PKG_VERSION").into(),
            providers,
            sessions,
            memories,
            profile_body,
        })
    })
}

#[tauri::command]
pub async fn data_export(db: State<'_, Db>) -> AppResult<ExportPayload> {
    build_export(&db)
}

#[tauri::command]
pub async fn data_export_file(db: State<'_, Db>, path: String) -> AppResult<String> {
    let payload = build_export(&db)?;
    let json = serde_json::to_string_pretty(&payload).map_err(|_| AppError::new("internal", "Gagal menyiapkan data export."))?;
    std::fs::write(&path, json).map_err(|e| AppError::new("io", format!("Gagal menulis file export: {e}")))?;
    Ok(path)
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub providers_added: usize,
    pub sessions_added: usize,
    pub messages_added: usize,
    pub memories_added: usize,
    pub profile_imported: bool,
}

fn import_payload(db: &Db, payload: ExportPayload) -> AppResult<ImportResult> {
    if payload.format != "homegpt-export-v1" {
        return Err(AppError::validation("Format file import tidak didukung."));
    }
    db.with(|conn| {
        let tx = conn.unchecked_transaction()?;
        let mut providers_added = 0usize;
        let mut sessions_added = 0usize;
        let mut messages_added = 0usize;
        let mut memories_added = 0usize;

        for p in &payload.providers {
            let exists: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM providers WHERE lower(name)=lower(?1) AND protocol=?2 AND base_url=?3",
                    rusqlite::params![p.name, p.protocol, p.base_url],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if exists > 0 {
                continue;
            }
            let pid = uuid::Uuid::new_v4().to_string();
            let now = now_iso();
            let enc = crate::vault::encrypt("").map_err(|e| AppError::new("vault", e))?;
            tx.execute(
                "INSERT INTO providers (id, name, protocol, base_url, api_key_enc, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?6)",
                rusqlite::params![pid, p.name, p.protocol, p.base_url, enc, now],
            )?;
            for m in &p.models {
                let mid = uuid::Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT OR IGNORE INTO models (id, provider_id, model_id, display_name, context_window, max_output, supports_vision, is_default, created_at)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                    rusqlite::params![mid, pid, m.model_id, m.display_name, m.context_window, m.max_output, m.supports_vision as i64, 0i64, now],
                )?;
            }
            let _ = tx.execute(
                "UPDATE models SET is_default = 1 WHERE id = (SELECT id FROM models WHERE provider_id = ?1 ORDER BY is_default DESC, created_at ASC LIMIT 1)",
                rusqlite::params![pid],
            );
            providers_added += 1;
        }

        for s in &payload.sessions {
            let sid = uuid::Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO sessions (id, title, model_id, status, parent_session_id, compacted_into, created_at, updated_at, work_dir)
                 VALUES (?1,?2,NULL,?3,NULL,NULL,?4,?5,?6)",
                rusqlite::params![sid, s.title, if s.status == "archived" { "archived" } else { "active" }, s.created_at, s.updated_at, s.work_dir],
            )?;
            sessions_added += 1;
            for m in &s.messages {
                let mid = uuid::Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO messages (id, session_id, role, created_at, input_tokens, output_tokens, feedback, feedback_note)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                    rusqlite::params![mid, sid, m.role, m.created_at, m.input_tokens, m.output_tokens, m.feedback, m.feedback_note],
                )?;
                messages_added += 1;
                for (seq, part) in m.parts.iter().enumerate() {
                    let partid = uuid::Uuid::new_v4().to_string();
                    tx.execute(
                        "INSERT INTO parts (id, message_id, seq, kind, content, tool_call_id, tool_name, tool_status, created_at)
                         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                        rusqlite::params![partid, mid, seq as i64, part.kind, part.content, part.tool_call_id, part.tool_name, part.tool_status, m.created_at],
                    )?;
                }
            }
        }

        for m in &payload.memories {
            let content = m.content.trim();
            if content.is_empty() {
                continue;
            }
            let exists: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM memories WHERE lower(trim(content)) = lower(trim(?1))",
                    rusqlite::params![content],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if exists > 0 {
                continue;
            }
            let id = uuid::Uuid::new_v4().to_string();
            let kind = match m.kind.as_str() {
                "preference" | "correction" | "project" | "fact" => m.kind.as_str(),
                _ => "fact",
            };
            tx.execute(
                "INSERT INTO memories (id, kind, content, pinned, source, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                rusqlite::params![id, kind, content, m.pinned as i64, m.source, m.created_at, m.updated_at],
            )?;
            memories_added += 1;
        }

        let mut profile_imported = false;
        let body = payload.profile_body.trim();
        if !body.is_empty() {
            let current: String = tx
                .query_row("SELECT body FROM profile WHERE id=1", [], |r| r.get(0))
                .unwrap_or_default();
            if current.trim().is_empty() {
                tx.execute(
                    "UPDATE profile SET body=?1, updated_at=?2 WHERE id=1",
                    rusqlite::params![body, now_iso()],
                )?;
                profile_imported = true;
            } else if current.trim() != body {
                let merged = format!("{}\n\n{}", current.trim(), body);
                let merged = if merged.chars().count() > 4000 { current.clone() } else { merged };
                if merged != current {
                    tx.execute(
                        "INSERT INTO profile_versions (body, reason, source, created_at) VALUES (?1, ?2, 'import', ?3)",
                        rusqlite::params![current, "Sebelum import", now_iso()],
                    )?;
                    tx.execute(
                        "UPDATE profile SET body=?1, updated_at=?2 WHERE id=1",
                        rusqlite::params![merged, now_iso()],
                    )?;
                    profile_imported = true;
                }
            }
        }

        tx.commit()?;
        Ok(ImportResult {
            providers_added,
            sessions_added,
            messages_added,
            memories_added,
            profile_imported,
        })
    })
}

#[tauri::command]
pub async fn data_import(db: State<'_, Db>, json: String) -> AppResult<ImportResult> {
    let payload: ExportPayload = serde_json::from_str(&json)
        .map_err(|_| AppError::validation("File import bukan format HomeGPT yang valid."))?;
    import_payload(&db, payload)
}

#[tauri::command]
pub async fn data_import_file(db: State<'_, Db>, path: String) -> AppResult<ImportResult> {
    let json = std::fs::read_to_string(&path)
        .map_err(|e| AppError::new("io", format!("Gagal membaca file import: {e}")))?;
    let payload: ExportPayload = serde_json::from_str(&json)
        .map_err(|_| AppError::validation("File import bukan format HomeGPT yang valid."))?;
    import_payload(&db, payload)
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ResetResult {
    pub ok: bool,
}

#[tauri::command]
pub async fn data_reset(db: State<'_, Db>, scope: String) -> AppResult<ResetResult> {
    db.with(|conn| {
        let tx = conn.unchecked_transaction()?;
        match scope.as_str() {
            "conversations" => {
                tx.execute_batch("DELETE FROM messages; DELETE FROM sessions; DELETE FROM todos; DELETE FROM activity;")?;
            }
            "memory" => {
                tx.execute_batch("DELETE FROM memories; DELETE FROM profile_versions; UPDATE profile SET body='', updated_at='1970-01-01T00:00:00.000Z' WHERE id=1;")?;
            }
            "all" => {
                tx.execute_batch("DELETE FROM messages; DELETE FROM sessions; DELETE FROM todos; DELETE FROM activity; DELETE FROM memories; DELETE FROM profile_versions; UPDATE profile SET body='', updated_at='1970-01-01T00:00:00.000Z' WHERE id=1; DELETE FROM settings; DELETE FROM providers;")?;
            }
            _ => return Err(AppError::validation("Scope reset tidak dikenal.")),
        }
        tx.commit()?;
        Ok(ResetResult { ok: true })
    })
}
