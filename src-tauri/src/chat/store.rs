use rusqlite::{params, Connection, OptionalExtension};

use crate::db::now_iso;
use crate::error::{AppError, AppResult};
use crate::providers::chat_types::ToolCall;

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SessionDto {
    pub id: String,
    pub title: String,
    pub model_id: Option<String>,
    pub status: String,
    pub parent_session_id: Option<String>,
    pub compacted_into: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub message_count: i64,
    pub last_message: Option<String>,
}

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PartDto {
    pub id: String,
    pub kind: String,
    pub content: String,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub tool_status: Option<String>,
}

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MessageDto {
    pub id: String,
    pub session_id: String,
    pub role: String,
    pub created_at: String,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub feedback: Option<i64>,
    pub parts: Vec<PartDto>,
}

pub fn create_session(conn: &Connection, title: Option<&str>) -> AppResult<SessionDto> {
    let now = now_iso();
    let id = uuid::Uuid::new_v4().to_string();
    let title = title.map(|t| t.trim()).filter(|t| !t.is_empty()).unwrap_or("Percakapan baru");
    conn.execute(
        "INSERT INTO sessions (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
        params![id, title, now],
    )?;
    get_session(conn, &id)
}

pub fn get_session(conn: &Connection, id: &str) -> AppResult<SessionDto> {
    let row = conn
        .query_row(
            "SELECT s.id, s.title, s.model_id, s.status, s.parent_session_id, s.compacted_into, s.created_at, s.updated_at,
                    (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id),
                    (SELECT p.content FROM messages m JOIN parts p ON p.message_id = m.id
                     WHERE m.session_id = s.id AND p.kind = 'text' AND m.role IN ('user','assistant')
                     ORDER BY m.created_at DESC, p.seq DESC LIMIT 1)
             FROM sessions s WHERE s.id = ?1",
            params![id],
            map_session_row,
        )
        .optional()?;
    row.ok_or_else(|| AppError::not_found("Sesi tidak ditemukan."))
}

fn map_session_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SessionDto> {
    Ok(SessionDto {
        id: r.get(0)?,
        title: r.get(1)?,
        model_id: r.get(2)?,
        status: r.get(3)?,
        parent_session_id: r.get(4)?,
        compacted_into: r.get(5)?,
        created_at: r.get(6)?,
        updated_at: r.get(7)?,
        message_count: r.get(8)?,
        last_message: r.get(9)?,
    })
}

pub fn list_sessions(conn: &Connection) -> AppResult<Vec<SessionDto>> {
    let mut stmt = conn.prepare(
        "SELECT s.id, s.title, s.model_id, s.status, s.parent_session_id, s.compacted_into, s.created_at, s.updated_at,
                (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id),
                (SELECT p.content FROM messages m JOIN parts p ON p.message_id = m.id
                 WHERE m.session_id = s.id AND p.kind = 'text' AND p.content <> ''
                 ORDER BY m.created_at DESC, p.seq DESC LIMIT 1)
         FROM sessions s ORDER BY s.updated_at DESC, s.created_at DESC",
    )?;
    let rows = stmt
        .query_map([], map_session_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn rename_session(conn: &Connection, id: &str, title: &str) -> AppResult<SessionDto> {
    let title = title.trim();
    if title.is_empty() {
        return Err(AppError::validation("Judul sesi tidak boleh kosong."));
    }
    if title.chars().count() > 80 {
        return Err(AppError::validation("Judul sesi maksimal 80 karakter."));
    }
    let affected = conn.execute(
        "UPDATE sessions SET title = ?1, updated_at = ?2 WHERE id = ?3",
        params![title, now_iso(), id],
    )?;
    if affected == 0 {
        return Err(AppError::not_found("Sesi tidak ditemukan."));
    }
    get_session(conn, id)
}

pub fn set_session_model(conn: &Connection, id: &str, model_pk: &str) -> AppResult<SessionDto> {
    let affected = conn.execute(
        "UPDATE sessions SET model_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![model_pk, now_iso(), id],
    )?;
    if affected == 0 {
        return Err(AppError::not_found("Sesi tidak ditemukan."));
    }
    get_session(conn, id)
}

pub fn touch_session(conn: &Connection, id: &str) -> AppResult<()> {
    conn.execute("UPDATE sessions SET updated_at = ?1 WHERE id = ?2", params![now_iso(), id])?;
    Ok(())
}

/// Hapus sesi. Anak-anak (hasil compact) ikut dihapus bila tidak punya induk lain;
/// di M2 cukup cascade pesan.
pub fn delete_session(conn: &Connection, id: &str) -> AppResult<()> {
    let affected = conn.execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
    if affected == 0 {
        return Err(AppError::not_found("Sesi tidak ditemukan."));
    }
    Ok(())
}

/// Judul otomatis dari pesan pertama: buang baris baru berlebih, potong 60 karakter di batas kata.
pub fn auto_title(text: &str) -> String {
    let cleaned: String = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let cleaned = cleaned.trim_matches(|c: char| c == '#' || c == '>' || c == '-' || c == ' ' || c == '*' || c == '`');
    if cleaned.is_empty() {
        return "Percakapan baru".into();
    }
    let max = 60usize;
    if cleaned.chars().count() <= max {
        return cleaned.to_string();
    }
    let cut: String = cleaned.chars().take(max).collect();
    match cut.rfind(' ') {
        Some(i) if i > 20 => format!("{}…", cut[..i].trim_end()),
        _ => format!("{}…", cut.trim_end()),
    }
}

/* --------------------------------- Pesan --------------------------------- */

pub fn list_messages(conn: &Connection, session_id: &str) -> AppResult<Vec<MessageDto>> {
    // Pastikan sesi ada supaya UI bisa membedakan "kosong" dan "tidak ditemukan".
    let exists: Option<i64> = conn
        .query_row("SELECT 1 FROM sessions WHERE id = ?1", params![session_id], |r| r.get(0))
        .optional()?;
    if exists.is_none() {
        return Err(AppError::not_found("Sesi tidak ditemukan."));
    }

    let mut stmt = conn.prepare(
        "SELECT id, session_id, role, created_at, input_tokens, output_tokens, feedback
         FROM messages WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
    )?;
    let mut messages: Vec<MessageDto> = stmt
        .query_map(params![session_id], |r| {
            Ok(MessageDto {
                id: r.get(0)?,
                session_id: r.get(1)?,
                role: r.get(2)?,
                created_at: r.get(3)?,
                input_tokens: r.get(4)?,
                output_tokens: r.get(5)?,
                feedback: r.get(6)?,
                parts: vec![],
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut part_stmt = conn.prepare(
        "SELECT id, kind, content, tool_call_id, tool_name, tool_status
         FROM parts WHERE message_id = ?1 ORDER BY seq ASC",
    )?;
    for m in messages.iter_mut() {
        m.parts = part_stmt
            .query_map(params![m.id], |r| {
                Ok(PartDto {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    content: r.get(2)?,
                    tool_call_id: r.get(3)?,
                    tool_name: r.get(4)?,
                    tool_status: r.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
    }
    Ok(messages)
}

pub fn set_feedback(conn: &Connection, message_id: &str, value: i64) -> AppResult<()> {
    if !(-1..=1).contains(&value) {
        return Err(AppError::validation("Nilai feedback harus -1, 0, atau 1."));
    }
    let affected = conn.execute(
        "UPDATE messages SET feedback = ?1 WHERE id = ?2",
        params![if value == 0 { None } else { Some(value) }, message_id],
    )?;
    if affected == 0 {
        return Err(AppError::not_found("Pesan tidak ditemukan."));
    }
    Ok(())
}

pub fn insert_message(conn: &Connection, session_id: &str, role: &str, id: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO messages (id, session_id, role, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, session_id, role, now_iso()],
    )?;
    Ok(())
}

pub fn append_part(
    conn: &Connection,
    message_id: &str,
    kind: &str,
    content: &str,
    tool_call_id: Option<&str>,
    tool_name: Option<&str>,
    tool_status: Option<&str>,
) -> AppResult<String> {
    let next_seq: i64 = conn.query_row(
        "SELECT COALESCE(MAX(seq), -1) + 1 FROM parts WHERE message_id = ?1",
        params![message_id],
        |r| r.get(0),
    )?;
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO parts (id, message_id, seq, kind, content, tool_call_id, tool_name, tool_status, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![id, message_id, next_seq, kind, content, tool_call_id, tool_name, tool_status, now_iso()],
    )?;
    Ok(id)
}

pub fn finish_assistant_message(
    conn: &Connection,
    message_id: &str,
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
) -> AppResult<()> {
    conn.execute(
        "UPDATE messages SET input_tokens = COALESCE(?2, input_tokens), output_tokens = COALESCE(?3, output_tokens) WHERE id = ?1",
        params![message_id, input_tokens, output_tokens],
    )?;
    Ok(())
}

/// Hapus semua pesan setelah `message_id` (inklusif bila `inclusive`), untuk regenerate / edit.
pub fn delete_messages_from(conn: &Connection, session_id: &str, message_id: &str, inclusive: bool) -> AppResult<()> {
    let target_time: Option<String> = conn
        .query_row(
            "SELECT created_at FROM messages WHERE id = ?1 AND session_id = ?2",
            params![message_id, session_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(target_time) = target_time else {
        return Err(AppError::not_found("Pesan tidak ditemukan."));
    };
    let target_rowid: i64 = conn.query_row(
        "SELECT rowid FROM messages WHERE id = ?1",
        params![message_id],
        |r| r.get(0),
    )?;
    if inclusive {
        conn.execute(
            "DELETE FROM messages WHERE session_id = ?1 AND (created_at > ?2 OR (created_at = ?2 AND rowid >= ?3))",
            params![session_id, target_time, target_rowid],
        )?;
    } else {
        conn.execute(
            "DELETE FROM messages WHERE session_id = ?1 AND (created_at > ?2 OR (created_at = ?2 AND rowid > ?3))",
            params![session_id, target_time, target_rowid],
        )?;
    }
    Ok(())
}

/// Ubah isi pesan user (edit lalu kirim ulang) dan hapus semua pesan sesudahnya.
pub fn edit_user_message(conn: &Connection, session_id: &str, message_id: &str, new_text: &str) -> AppResult<()> {
    let role: Option<String> = conn
        .query_row(
            "SELECT role FROM messages WHERE id = ?1 AND session_id = ?2",
            params![message_id, session_id],
            |r| r.get(0),
        )
        .optional()?;
    match role.as_deref() {
        Some("user") => {}
        Some(_) => return Err(AppError::validation("Hanya pesan pengguna yang bisa diedit.")),
        None => return Err(AppError::not_found("Pesan tidak ditemukan.")),
    }
    conn.execute("UPDATE parts SET content = ?1 WHERE message_id = ?2 AND kind = 'text'", params![new_text, message_id])?;
    delete_messages_from(conn, session_id, message_id, false)
}

/// Riwayat untuk dikirim ke provider: role user/assistant/tool, digabung per pesan assistant.
pub fn history_for_provider(conn: &Connection, session_id: &str) -> AppResult<Vec<crate::providers::chat_types::ChatMessage>> {
    use crate::providers::chat_types::ChatMessage;

    let mut stmt = conn.prepare(
        "SELECT id, role FROM messages WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
    )?;
    let msgs: Vec<(String, String)> = stmt
        .query_map(params![session_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;

    let mut out: Vec<ChatMessage> = Vec::new();
    for (mid, role) in msgs {
        let mut pstmt = conn.prepare(
            "SELECT kind, content, tool_call_id, tool_name FROM parts WHERE message_id = ?1 ORDER BY seq ASC",
        )?;
        let parts: Vec<(String, String, Option<String>, Option<String>)> = pstmt
            .query_map(params![mid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<Vec<_>, _>>()?;

        if role == "user" {
            let text: Vec<&str> = parts
                .iter()
                .filter(|(k, c, _, _)| k == "text" && !c.trim().is_empty())
                .map(|(_, c, _, _)| c.as_str())
                .collect();
            if !text.is_empty() {
                out.push(ChatMessage::user(text.join("\n\n")));
            }
            continue;
        }

        // assistant: gabungkan teks menjadi satu pesan assistant (tool calls diabaikan di M2),
        // lalu hasil tool sebagai pesan tool berurutan.
        let mut text = String::new();
        let mut tool_calls: Vec<ToolCall> = Vec::new();
        let mut tool_results: Vec<ChatMessage> = Vec::new();
        let mut pending_calls: Vec<ToolCall> = Vec::new();
        for (kind, content, call_id, name) in &parts {
            match kind.as_str() {
                "text" if !content.is_empty() => {
                    if !text.is_empty() {
                        text.push_str("\n\n");
                    }
                    text.push_str(content);
                }
                "tool_call" => {
                    if let Some(call_id) = call_id {
                        let name = name.clone().unwrap_or_default();
                        pending_calls.push(ToolCall {
                            id: call_id.clone(),
                            name: name.clone(),
                            arguments: content.clone(),
                        });
                    }
                }
                "tool_result" => {
                    // Temukan nama tool dari call yang cocok (bila ada).
                    let tool_name = pending_calls
                        .iter()
                        .find(|c| Some(&c.id) == call_id.as_ref())
                        .map(|c| c.name.clone())
                        .or_else(|| name.clone())
                        .unwrap_or_default();
                    tool_results.push(ChatMessage::tool_result(call_id.clone().unwrap_or_default(), tool_name, content.clone()));
                }
                _ => {}
            }
        }
        if !pending_calls.is_empty() {
            tool_calls.extend(pending_calls);
        }
        if !text.is_empty() || !tool_calls.is_empty() {
            out.push(ChatMessage::assistant(text, tool_calls));
        }
        out.extend(tool_results);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_conn() -> Connection {
        let mut path = std::env::temp_dir();
        path.push(format!("homegpt-chat-test-{}.db", uuid::Uuid::new_v4()));
        let conn = Connection::open(path).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        crate::db::migrate(&conn).unwrap();
        conn
    }

    #[test]
    fn auto_title_cleans_markdown_and_truncates() {
        assert_eq!(auto_title("# Halo dunia\n\nini pesan"), "Halo dunia ini pesan");
        assert_eq!(auto_title("   "), "Percakapan baru");
        let long = "a".repeat(100);
        let t = auto_title(&long);
        assert!(t.chars().count() <= 61);
        assert!(t.ends_with('…'));
    }

    #[test]
    fn session_crud_and_message_flow() {
        let conn = temp_conn();
        let s = create_session(&conn, None).unwrap();
        assert_eq!(s.title, "Percakapan baru");

        insert_message(&conn, &s.id, "user", "u1").unwrap();
        append_part(&conn, "u1", "text", "Halo", None, None, None).unwrap();

        insert_message(&conn, &s.id, "assistant", "a1").unwrap();
        append_part(&conn, "a1", "text", "Hai juga", None, None, None).unwrap();
        finish_assistant_message(&conn, "a1", Some(10), Some(3)).unwrap();

        let msgs = list_messages(&conn, &s.id).unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1].parts[0].content, "Hai juga");
        assert_eq!(msgs[1].output_tokens, Some(3));

        // riwayat provider
        let hist = history_for_provider(&conn, &s.id).unwrap();
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[0].role, "user");
        assert_eq!(hist[1].content, "Hai juga");

        // edit pesan user -> pesan sesudahnya terhapus
        edit_user_message(&conn, &s.id, "u1", "Halo lagi").unwrap();
        let msgs = list_messages(&conn, &s.id).unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].parts[0].content, "Halo lagi");

        // rename & set model
        let renamed = rename_session(&conn, &s.id, "Judul baru").unwrap();
        assert_eq!(renamed.title, "Judul baru");
        assert!(rename_session(&conn, &s.id, "  ").is_err());

        // hapus
        delete_session(&conn, &s.id).unwrap();
        assert!(get_session(&conn, &s.id).is_err());
        let orphans: i64 = conn.query_row("SELECT COUNT(*) FROM parts", [], |r| r.get(0)).unwrap();
        assert_eq!(orphans, 0);
    }

    #[test]
    fn delete_from_message_keeps_prefix() {
        let conn = temp_conn();
        let s = create_session(&conn, Some("Tes")).unwrap();
        for (id, role) in [("u1", "user"), ("a1", "assistant"), ("u2", "user"), ("a2", "assistant")] {
            insert_message(&conn, &s.id, role, id).unwrap();
            append_part(&conn, id, "text", id, None, None, None).unwrap();
        }
        delete_messages_from(&conn, &s.id, "u2", true).unwrap();
        let ids: Vec<String> = list_messages(&conn, &s.id).unwrap().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, vec!["u1", "a1"]);
    }

    #[test]
    fn history_includes_tool_roundtrip_in_order() {
        let conn = temp_conn();
        let s = create_session(&conn, None).unwrap();
        insert_message(&conn, &s.id, "user", "u1").unwrap();
        append_part(&conn, "u1", "text", "baca file", None, None, None).unwrap();
        insert_message(&conn, &s.id, "assistant", "a1").unwrap();
        append_part(&conn, "a1", "text", "Saya baca dulu.", None, None, None).unwrap();
        append_part(&conn, "a1", "tool_call", r#"{"path":"a.txt"}"#, Some("call_1"), Some("read_file"), Some("ok")).unwrap();
        append_part(&conn, "a1", "tool_result", "isi file", Some("call_1"), Some("read_file"), Some("ok")).unwrap();
        append_part(&conn, "a1", "text", "Isinya: isi file", None, None, None).unwrap();

        let hist = history_for_provider(&conn, &s.id).unwrap();
        assert_eq!(hist.len(), 3);
        assert_eq!(hist[1].role, "assistant");
        assert_eq!(hist[1].tool_calls.len(), 1);
        assert_eq!(hist[1].tool_calls[0].name, "read_file");
        assert!(hist[1].content.contains("Saya baca dulu."));
        assert_eq!(hist[2].role, "tool");
        assert_eq!(hist[2].tool_call_id.as_deref(), Some("call_1"));
        assert_eq!(hist[2].tool_name.as_deref(), Some("read_file"));
    }
}
