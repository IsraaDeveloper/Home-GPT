//! Riwayat percakapan yang dipadatkan untuk dikirim ke provider.

use rusqlite::{params, Connection};

use crate::error::AppResult;
use crate::providers::chat_types::{ChatMessage, ToolCall};

/// Satu item riwayat yang siap dikonversi ke format provider.
#[derive(Debug, Clone, PartialEq)]
pub enum HistoryItem {
    User { text: String },
    Assistant { text: String, tool_calls: Vec<ToolCall> },
    Tool { call_id: String, name: String, content: String },
}

impl From<HistoryItem> for ChatMessage {
    fn from(item: HistoryItem) -> Self {
        match item {
            HistoryItem::User { text } => ChatMessage::user(text),
            HistoryItem::Assistant { text, tool_calls } => ChatMessage::assistant(text, tool_calls),
            HistoryItem::Tool { call_id, name, content } => ChatMessage::tool_result(call_id, name, content),
        }
    }
}

/// Ambil isi `output` dari konten JSON bagian tool_result (format: {output, preview, ok, data}).
fn tool_result_text(raw: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(raw) {
        Ok(v) => v
            .get("output")
            .and_then(|o| o.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| raw.to_string()),
        Err(_) => raw.to_string(),
    }
}

/// Bangun riwayat dari DB. Satu pesan assistant di DB bisa berisi beberapa "langkah":
/// teks → tool_call → tool_result → teks lanjutan. Penting: identitas pesan assistant
/// di provider berbeda dengan pesan di DB; di sini tiap kelompok teks+tool_call sebelum
/// tool_result menjadi satu pesan assistant tersendiri (karena itu yang diharapkan API).
///
/// `before_message_id`: bila diisi, hanya ambil pesan sampai sebelum pesan itu (dipakai
/// saat regenerate: pesan assistant yang diganti sudah dihapus dari DB, jadi tidak perlu).
pub fn load_history(conn: &Connection, session_id: &str) -> AppResult<Vec<HistoryItem>> {
    let mut stmt = conn.prepare(
        "SELECT id, role FROM messages WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
    )?;
    let msgs: Vec<(String, String)> = stmt
        .query_map(params![session_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;

    let mut out: Vec<HistoryItem> = Vec::new();
    for (mid, role) in msgs {
        let mut pstmt = conn.prepare(
            "SELECT kind, content, tool_call_id, tool_name FROM parts WHERE message_id = ?1 ORDER BY seq ASC",
        )?;
        let parts: Vec<(String, String, Option<String>, Option<String>)> = pstmt
            .query_map(params![mid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<Vec<_>, _>>()?;

        // Pesan pertama sesi lanjutan dikirim runner sebagai system tambahan, bukan sebagai giliran user.
        if role == "user" {
            let text: Vec<&str> = parts
                .iter()
                .filter(|(k, c, _, _)| k == "text" && !c.trim().is_empty())
                .map(|(_, c, _, _)| c.as_str())
                .collect();
            if !text.is_empty() {
                out.push(HistoryItem::User { text: text.join("\n\n") });
            }
            continue;
        }

        // assistant
        let mut text = String::new();
        let mut calls: Vec<ToolCall> = Vec::new();
        for (kind, content, call_id, name) in &parts {
            match kind.as_str() {
                "text" if !content.trim().is_empty() => {
                    if !text.is_empty() {
                        text.push_str("\n\n");
                    }
                    text.push_str(content);
                }
                "tool_call" => {
                    if let Some(cid) = call_id {
                        calls.push(ToolCall {
                            id: cid.clone(),
                            name: name.clone().unwrap_or_default(),
                            arguments: if content.trim().is_empty() { "{}".into() } else { content.clone() },
                        });
                    }
                }
                "tool_result" => {
                    // Tutup langkah assistant saat ini, lalu tambahkan hasil tool.
                    if !text.is_empty() || !calls.is_empty() {
                        out.push(HistoryItem::Assistant { text: std::mem::take(&mut text), tool_calls: std::mem::take(&mut calls) });
                    }
                    let cid = call_id.clone().unwrap_or_default();
                    let tool_name = name.clone().unwrap_or_default();
                    out.push(HistoryItem::Tool { call_id: cid, name: tool_name, content: tool_result_text(content) });
                }
                _ => {}
            }
        }
        if !text.is_empty() || !calls.is_empty() {
            out.push(HistoryItem::Assistant { text, tool_calls: calls });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::store::*;

    fn temp_conn() -> Connection {
        let mut path = std::env::temp_dir();
        path.push(format!("homegpt-messages-test-{}.db", uuid::Uuid::new_v4()));
        let conn = Connection::open(path).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        crate::db::migrate(&conn).unwrap();
        conn
    }

    #[test]
    fn plain_chat_history() {
        let conn = temp_conn();
        let s = create_session(&conn, None, None).unwrap();
        insert_message(&conn, &s.id, "user", "u1").unwrap();
        append_part(&conn, "u1", "text", "halo", None, None, None).unwrap();
        insert_message(&conn, &s.id, "assistant", "a1").unwrap();
        append_part(&conn, "a1", "text", "hai", None, None, None).unwrap();
        let h = load_history(&conn, &s.id).unwrap();
        assert_eq!(h.len(), 2);
        assert!(matches!(&h[0], HistoryItem::User { text } if text == "halo"));
        assert!(matches!(&h[1], HistoryItem::Assistant { text, tool_calls } if text == "hai" && tool_calls.is_empty()));
    }

    #[test]
    fn tool_loop_history_is_split_into_provider_turns() {
        let conn = temp_conn();
        let s = create_session(&conn, None, None).unwrap();
        insert_message(&conn, &s.id, "user", "u1").unwrap();
        append_part(&conn, "u1", "text", "baca a.txt", None, None, None).unwrap();
        insert_message(&conn, &s.id, "assistant", "a1").unwrap();
        // langkah 1: reasoning + teks + tool_call
        append_part(&conn, "a1", "reasoning", "saya perlu baca", None, None, None).unwrap();
        append_part(&conn, "a1", "text", "Saya baca dulu.", None, None, Some("done")).unwrap();
        append_part(&conn, "a1", "tool_call", r#"{"path":"a.txt"}"#, Some("call_1"), Some("read_file"), Some("ok")).unwrap();
        append_part(
            &conn,
            "a1",
            "tool_result",
            &serde_json::json!({"output":"isi file","preview":"Baca a.txt","ok":true}).to_string(),
            Some("call_1"),
            Some("read_file"),
            Some("ok"),
        )
        .unwrap();
        // langkah 2: jawaban final
        append_part(&conn, "a1", "text", "Isinya: isi file", None, None, Some("done")).unwrap();

        let h = load_history(&conn, &s.id).unwrap();
        assert_eq!(h.len(), 4);
        assert!(matches!(&h[0], HistoryItem::User { text } if text == "baca a.txt"));
        match &h[1] {
            HistoryItem::Assistant { text, tool_calls } => {
                assert_eq!(text, "Saya baca dulu.");
                assert_eq!(tool_calls.len(), 1);
                assert_eq!(tool_calls[0].name, "read_file");
                assert_eq!(tool_calls[0].arguments, r#"{"path":"a.txt"}"#);
            }
            other => panic!("harusnya Assistant, dapat {other:?}"),
        }
        match &h[2] {
            HistoryItem::Tool { call_id, name, content } => {
                assert_eq!(call_id, "call_1");
                assert_eq!(name, "read_file");
                // Yang dikirim ke provider adalah output mentah, bukan JSON bungkusnya.
                assert_eq!(content, "isi file");
            }
            other => panic!("harusnya Tool, dapat {other:?}"),
        }
        assert!(matches!(&h[3], HistoryItem::Assistant { text, .. } if text == "Isinya: isi file"));

        // Konversi ke ChatMessage: assistant dengan tool_calls lalu tool result.
        let cm: Vec<ChatMessage> = h.into_iter().map(Into::into).collect();
        assert_eq!(cm[1].role, "assistant");
        assert_eq!(cm[1].tool_calls.len(), 1);
        assert_eq!(cm[2].role, "tool");
        assert_eq!(cm[2].tool_call_id.as_deref(), Some("call_1"));
    }

    #[test]
    fn two_tool_rounds_in_one_assistant_message() {
        let conn = temp_conn();
        let s = create_session(&conn, None, None).unwrap();
        insert_message(&conn, &s.id, "user", "u1").unwrap();
        append_part(&conn, "u1", "text", "kerja", None, None, None).unwrap();
        insert_message(&conn, &s.id, "assistant", "a1").unwrap();
        append_part(&conn, "a1", "tool_call", r#"{"pattern":"*.rs"}"#, Some("c1"), Some("glob"), Some("ok")).unwrap();
        append_part(&conn, "a1", "tool_result", r#"{"output":"a.rs"}"#, Some("c1"), Some("glob"), Some("ok")).unwrap();
        append_part(&conn, "a1", "tool_call", r#"{"path":"a.rs"}"#, Some("c2"), Some("read_file"), Some("ok")).unwrap();
        append_part(&conn, "a1", "tool_result", r#"{"output":"fn main(){}"}"#, Some("c2"), Some("read_file"), Some("ok")).unwrap();
        append_part(&conn, "a1", "text", "Selesai.", None, None, Some("done")).unwrap();

        let h = load_history(&conn, &s.id).unwrap();
        // user, assistant(calls c1), tool(c1), assistant(calls c2), tool(c2), assistant(text final)
        assert_eq!(h.len(), 6);
        assert!(matches!(&h[1], HistoryItem::Assistant { tool_calls, .. } if tool_calls.len() == 1 && tool_calls[0].id == "c1"));
        assert!(matches!(&h[3], HistoryItem::Assistant { tool_calls, .. } if tool_calls.len() == 1 && tool_calls[0].id == "c2"));
        assert!(matches!(&h[5], HistoryItem::Assistant { text, .. } if text == "Selesai."));
    }
}
