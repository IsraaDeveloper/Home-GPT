//! Penyimpanan log aktivitas tool + hitungan pemakaian.
//! Semua aksi tool (baca, tulis, hapus, terminal) dicatat di tabel `activity`.

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::db::{now_iso, Db};
use crate::error::AppResult;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ActivityDto {
    pub id: String,
    pub session_id: Option<String>,
    pub session_title: Option<String>,
    pub ts: String,
    pub tool: String,
    pub args_json: String,
    pub ok: bool,
    pub summary: String,
    pub duration_ms: i64,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ActivityInput {
    pub session_id: Option<String>,
    pub tool: String,
    pub args_json: String,
    pub ok: bool,
    pub summary: String,
    pub duration_ms: i64,
}

pub fn insert_activity(db: &Db, a: &ActivityInput) -> AppResult<String> {
    let id = uuid::Uuid::new_v4().to_string();
    let summary: String = a.summary.chars().take(300).collect();
    let args: String = a.args_json.chars().take(8000).collect();
    db.with(|conn| {
        conn.execute(
            "INSERT INTO activity (id, session_id, ts, tool, args_json, ok, summary, duration_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, a.session_id, now_iso(), a.tool, args, a.ok as i64, summary, a.duration_ms.max(0)],
        )?;
        Ok(())
    })?;
    Ok(id)
}

pub fn list_activity(db: &Db, session_id: Option<&str>, tool: Option<&str>, limit: i64) -> AppResult<Vec<ActivityDto>> {
    let limit = limit.clamp(1, 500);
    db.with(|conn| {
        let mut stmt = conn.prepare(
            "SELECT a.id, a.session_id, s.title, a.ts, a.tool, a.args_json, a.ok, a.summary, a.duration_ms
             FROM activity a LEFT JOIN sessions s ON s.id = a.session_id
             WHERE (?1 IS NULL OR a.session_id = ?1) AND (?2 IS NULL OR a.tool = ?2)
             ORDER BY a.ts DESC, a.rowid DESC LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(params![session_id, tool, limit], |r| {
                Ok(ActivityDto {
                    id: r.get(0)?,
                    session_id: r.get(1)?,
                    session_title: r.get(2)?,
                    ts: r.get(3)?,
                    tool: r.get(4)?,
                    args_json: r.get(5)?,
                    ok: r.get::<_, i64>(6)? != 0,
                    summary: r.get(7)?,
                    duration_ms: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
}

pub fn clear_activity(db: &Db) -> AppResult<()> {
    db.with(|conn| {
        conn.execute("DELETE FROM activity", [])?;
        Ok(())
    })
}

pub fn distinct_tools(db: &Db) -> AppResult<Vec<String>> {
    db.with(|conn| {
        let mut stmt = conn.prepare("SELECT DISTINCT tool FROM activity ORDER BY tool")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> Db {
        let mut path = std::env::temp_dir();
        path.push(format!("homegpt-activity-test-{}.db", uuid::Uuid::new_v4()));
        let db = Db::open(&path).unwrap();
        db.with(|c| crate::db::migrate(c)).unwrap();
        db
    }

    #[test]
    fn insert_list_filter_and_clear() {
        let db = temp_db();
        let a = ActivityInput { session_id: None, tool: "read_file".into(), args_json: r#"{"path":"a.txt"}"#.into(), ok: true, summary: "Baca a.txt".into(), duration_ms: 3 };
        insert_activity(&db, &a).unwrap();
        let b = ActivityInput { tool: "run_command".into(), args_json: r#"{"command":"echo hi"}"#.into(), ok: false, summary: "exit 1".into(), ..a.clone() };
        insert_activity(&db, &b).unwrap();

        let all = list_activity(&db, None, None, 50).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].tool, "run_command");
        assert!(!all[0].ok);

        let only = list_activity(&db, None, Some("read_file"), 50).unwrap();
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].tool, "read_file");

        let tools = distinct_tools(&db).unwrap();
        assert_eq!(tools, vec!["read_file".to_string(), "run_command".to_string()]);

        clear_activity(&db).unwrap();
        assert!(list_activity(&db, None, None, 50).unwrap().is_empty());
    }
}


