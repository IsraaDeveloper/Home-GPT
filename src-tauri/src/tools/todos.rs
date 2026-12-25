//! Tool set_todos: checklist tugas per sesi untuk tugas multi-langkah.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::db::Db;
use crate::tools::{ToolCtx, ToolError, ToolOutcome};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TodoItem {
    pub text: String,
    /// pending | in_progress | done | cancelled
    pub status: String,
}

pub fn validate_items(items: &[TodoItem]) -> Result<Vec<TodoItem>, ToolError> {
    if items.len() > 40 {
        return Err(ToolError::new("validation", "Daftar tugas maksimal 40 item."));
    }
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        let text = it.text.trim().to_string();
        if text.is_empty() {
            return Err(ToolError::new("validation", "Teks tugas tidak boleh kosong."));
        }
        if text.chars().count() > 200 {
            return Err(ToolError::new("validation", "Teks tugas maksimal 200 karakter."));
        }
        let status = match it.status.as_str() {
            "pending" | "in_progress" | "done" | "cancelled" => it.status.clone(),
            other => {
                return Err(ToolError::new(
                    "validation",
                    format!("Status tugas tidak dikenal: '{other}'. Pakai pending, in_progress, done, atau cancelled."),
                ))
            }
        };
        out.push(TodoItem { text, status });
    }
    Ok(out)
}

pub fn load_todos(db: &Db, session_id: &str) -> Vec<TodoItem> {
    let raw: Option<String> = db
        .with(|conn| {
            let v = conn
                .query_row("SELECT items_json FROM todos WHERE session_id = ?1", rusqlite::params![session_id], |r| r.get(0))
                .ok();
            Ok(v)
        })
        .unwrap_or(None);
    raw.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_todos(db: &Db, session_id: &str, items: &[TodoItem]) -> Result<(), ToolError> {
    let json = serde_json::to_string(items).map_err(|e| ToolError::new("internal", format!("Gagal menyimpan tugas: {e}")))?;
    db.with(|conn| {
        conn.execute(
            "INSERT INTO todos (session_id, items_json, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(session_id) DO UPDATE SET items_json = excluded.items_json, updated_at = excluded.updated_at",
            rusqlite::params![session_id, json, crate::db::now_iso()],
        )?;
        Ok(())
    })
    .map_err(|e| ToolError::new("internal", e.message))?;
    Ok(())
}

pub async fn set_todos(ctx: &ToolCtx<'_>, args: &Value, on_update: Option<&(dyn Fn(&Value) + Send + Sync)>) -> Result<ToolOutcome, ToolError> {
    let raw = args.get("todos").and_then(|v| v.as_array()).ok_or_else(|| ToolError::new("validation", "Field 'todos' harus berupa array."))?;
    let mut items = Vec::with_capacity(raw.len());
    for v in raw {
        let text = v.get("text").and_then(|t| t.as_str()).unwrap_or("");
        let status = v.get("status").and_then(|t| t.as_str()).unwrap_or("pending");
        items.push(TodoItem { text: text.to_string(), status: status.to_string() });
    }
    let items = validate_items(&items)?;
    let Some(db) = ctx.db else {
        return Err(ToolError::new("internal", "Database tidak tersedia untuk menyimpan tugas."));
    };
    save_todos(db, ctx.session_id, &items)?;
    let payload = json!({"sessionId": ctx.session_id, "todos": items});
    if let Some(cb) = on_update {
        cb(&payload);
    }
    let done = items.iter().filter(|i| i.status == "done").count();
    let lines: Vec<String> = items
        .iter()
        .map(|i| {
            let mark = match i.status.as_str() {
                "done" => "[x]",
                "in_progress" => "[~]",
                "cancelled" => "[-]",
                _ => "[ ]",
            };
            format!("{mark} {}", i.text)
        })
        .collect();
    Ok(ToolOutcome {
        ok: true,
        content: format!("Daftar tugas diperbarui ({done}/{} selesai).\n{}", items.len(), lines.join("\n")),
        preview: format!("Tugas: {done}/{} selesai", items.len()),
        data: Some(json!({"kind": "todos", "todos": items})),
        cancelled: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_todos() {
        let ok = validate_items(&[
            TodoItem { text: " Baca file ".into(), status: "done".into() },
            TodoItem { text: "Edit".into(), status: "pending".into() },
        ])
        .unwrap();
        assert_eq!(ok[0].text, "Baca file");
        assert!(validate_items(&[TodoItem { text: "x".into(), status: "selesai".into() }]).is_err());
        assert!(validate_items(&[TodoItem { text: "  ".into(), status: "pending".into() }]).is_err());
    }
}
