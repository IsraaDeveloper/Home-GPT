//! Evaluasi umpan balik pengguna (👍/👎 + catatan).
//!
//! Dipanggil setelah pengguna memberi umpan balik. Satu panggilan model non-stream diberi:
//! profil saat ini, memori yang ada, dan daftar umpan balik terbaru (dengan cuplikan
//! pertanyaan & jawaban). Model boleh memanggil `update_profile` dan/atau `save_memory`
//! bila polanya jelas; bila tidak ada pola, model cukup menjawab tanpa tool (tidak ada perubahan).

use rusqlite::params;
use serde_json::{json, Value};

use crate::chat::resolve::resolve_model;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::memory as mem;
use crate::providers::chat_types::ChatMessage;
use crate::providers::dialect::{build_anthropic_body, build_openai_body, RequestOptions, ToolSpec};
use crate::providers::http::{auth_headers, status_error};
use crate::providers::types::Protocol;
use crate::providers::url::{chat_endpoint, normalize_base_url};

pub const EVAL_SYSTEM: &str = "Kamu mengevaluasi umpan balik (jempol atas/bawah + catatan) pengguna terhadap jawaban asisten AI bernama HomeGPT. \
Tujuanmu: memutuskan apakah ada pola preferensi yang layak dijadikan aturan permanen agar HomeGPT lebih sesuai keinginan pengguna.

Aturan:
- Perbarui profil HANYA bila ada pola yang jelas dari beberapa umpan balik atau pernyataan eksplisit pengguna. Satu kejadian kecil belum cukup.
- Profil adalah dokumen markdown ringkas (maks 4000 karakter) tentang cara pengguna bekerja dan gaya jawaban yang disukai: bahasa, panjang, format, tingkat detail, hal yang tidak disukai. Tulis ulang seluruh isi profil (gabungkan yang lama dengan yang baru); jangan menghapus aturan lama yang masih berlaku.
- Bila umpan balik berisi fakta stabil baru tentang pengguna (proyek, peran, teknologi), boleh simpan lewat save_memory.
- Jangan membuat kesimpulan berlebihan dari catatan yang sangat singkat. Jangan menyimpan rahasia.
- Bila tidak ada yang layak diubah, JANGAN memanggil tool apa pun dan jawab singkat 'Tidak ada perubahan'.

Gunakan alat yang tersedia seperlunya.";

pub fn feedback_tools() -> Vec<ToolSpec> {
    let specs = crate::tools::registry::specs();
    let pick = |name: &str| -> Option<ToolSpec> {
        specs.iter().find(|s| s["name"] == name).map(|s| ToolSpec {
            name: name.to_string(),
            description: s["description"].as_str().unwrap_or("").to_string(),
            parameters: s["parameters"].clone(),
        })
    };
    [pick("update_profile"), pick("save_memory")].into_iter().flatten().collect()
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackEntry {
    pub message_id: String,
    /// 1 = jempol atas, -1 = jempol bawah.
    pub value: i64,
    pub note: Option<String>,
    pub user_text: String,
    pub assistant_text: String,
    pub created_at: String,
}

/// Umpan balik terbaru (yang terakhir diubah lebih dulu). `only_after` membatasi ke pesan milik sesi tertentu bila diisi.
pub fn recent_feedback(conn: &rusqlite::Connection, limit: usize) -> AppResult<Vec<FeedbackEntry>> {
    // Pesan dengan feedback, urut waktu pesan; cuplikan diambil dari pesan itu (assistant) dan pesan user sebelumnya.
    let mut stmt = conn.prepare(
        "SELECT id, session_id, role, feedback, feedback_note, created_at FROM messages WHERE feedback IS NOT NULL ORDER BY created_at DESC, rowid DESC LIMIT ?1",
    )?;
    let rows: Vec<(String, String, String, i64, Option<String>, String)> = stmt
        .query_map(params![limit as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut out = Vec::with_capacity(rows.len());
    for (mid, sid, role, value, note, created_at) in rows {
        if role != "assistant" {
            continue;
        }
        let assistant_text: String = conn
            .query_row(
                "SELECT COALESCE(GROUP_CONCAT(content, ' '), '') FROM parts WHERE message_id = ?1 AND kind = 'text'",
                params![mid],
                |r| r.get(0),
            )
            .unwrap_or_default();
        // Pesan user terakhir sebelum pesan assistant ini di sesi yang sama.
        let user_text: String = conn
            .query_row(
                "SELECT COALESCE((SELECT GROUP_CONCAT(p.content, ' ') FROM parts p WHERE p.message_id = m.id AND p.kind = 'text'), '')
                 FROM messages m
                 WHERE m.session_id = ?1 AND m.role = 'user'
                   AND (m.created_at < ?2 OR (m.created_at = ?2 AND m.rowid < (SELECT rowid FROM messages WHERE id = ?3)))
                 ORDER BY m.created_at DESC, m.rowid DESC LIMIT 1",
                params![sid, created_at, mid],
                |r| r.get(0),
            )
            .unwrap_or_default();
        out.push(FeedbackEntry {
            message_id: mid,
            value,
            note: note.filter(|n| !n.trim().is_empty()),
            user_text: clip(&user_text, 500),
            assistant_text: clip(&assistant_text, 700),
            created_at,
        });
    }
    Ok(out)
}

fn clip(s: &str, max_chars: usize) -> String {
    let cleaned = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.chars().count() <= max_chars {
        return cleaned;
    }
    let t: String = cleaned.chars().take(max_chars).collect();
    format!("{}…", t.trim_end())
}

pub fn build_eval_prompt(profile: &str, memories: &[mem::MemoryDto], feedback: &[FeedbackEntry]) -> String {
    let mut s = String::new();
    s.push_str("## Profil pengguna saat ini\n");
    s.push_str(if profile.trim().is_empty() { "(masih kosong)" } else { profile.trim() });
    s.push_str("\n\n## Memori yang sudah tersimpan\n");
    if memories.is_empty() {
        s.push_str("(belum ada)\n");
    } else {
        for m in memories.iter().take(30) {
            s.push_str(&format!("- [{}] {}\n", m.kind, m.content));
        }
    }
    s.push_str("\n## Umpan balik terbaru\n");
    for (i, f) in feedback.iter().enumerate() {
        let thumb = if f.value > 0 { "JEMPOL ATAS (bagus)" } else { "JEMPOL BAWAH (kurang bagus)" };
        s.push_str(&format!("\n### Umpan balik {}\n- Penilaian: {}\n", i + 1, thumb));
        if let Some(note) = &f.note {
            s.push_str(&format!("- Catatan pengguna: \"{}\"\n", note));
        }
        s.push_str(&format!("- Pertanyaan pengguna: {}\n", f.user_text));
        s.push_str(&format!("- Jawaban yang dinilai: {}\n", f.assistant_text));
    }
    s.push_str(
        "\n## Tugasmu\nTentukan apakah ada pola yang layak diubah menjadi aturan profil atau memori. \
Bila ya, panggil update_profile (dengan isi profil LENGKAP yang baru, mempertahankan aturan lama yang masih berlaku) dan/atau save_memory. \
Bila tidak, jangan panggil tool apa pun.",
    );
    s
}

#[derive(Debug, Clone, serde::Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EvalResult {
    pub profile_changed: bool,
    pub memories_saved: usize,
    pub profile_reason: Option<String>,
    pub saved_memory_contents: Vec<String>,
    /// Jumlah umpan balik yang ikut dievaluasi.
    pub feedback_count: usize,
}

/// Jalankan evaluasi untuk umpan balik yang ada. Memakai model default global (atau model sesi).
/// Tidak pernah mengembalikan error yang mengganggu UI umpan balik: error dikembalikan sebagai Result
/// dan pemanggil boleh mengabaikannya (umpan balik tetap tersimpan).
pub fn run_feedback_eval(db: &Db, http: &reqwest::Client, session_id: Option<&str>) -> AppResult<EvalResult> {
    let feedback = db.with(|conn| recent_feedback(conn, 16))?;
    if feedback.is_empty() {
        return Ok(EvalResult::default());
    }

    // Model: model sesi (bila ada) atau default global.
    let model_pk = db
        .with(|conn| {
            let mut pk: Option<String> = None;
            if let Some(sid) = session_id {
                pk = conn.query_row("SELECT model_id FROM sessions WHERE id = ?1", params![sid], |r| r.get(0)).ok().flatten();
            }
            if pk.is_none() {
                pk = crate::chat::resolve::first_default_model_pk_conn(conn)?;
            }
            Ok(pk)
        })?
        .ok_or_else(|| AppError::validation("Belum ada model untuk evaluasi."))?;

    let resolved = resolve_model(db, &model_pk)?;
    let base_url = normalize_base_url(resolved.protocol, &resolved.base_url)?;
    let (profile, existing) = db.with(|conn| {
        let p = mem::get_profile(conn)?;
        let m = mem::list_memories(conn)?;
        Ok((p, m))
    })?;
    let prompt = build_eval_prompt(&profile.body, &existing, &feedback);
    let tools = feedback_tools();
    let messages = vec![ChatMessage::user(prompt)];
    let max_tokens = 2048i64;

    let body = match resolved.protocol {
        Protocol::Openai => build_openai_body(Some(EVAL_SYSTEM), &resolved.model.model_id, &messages, &tools, max_tokens, false, &RequestOptions::default()),
        Protocol::Anthropic => build_anthropic_body(Some(EVAL_SYSTEM), &resolved.model.model_id, &messages, &tools, max_tokens, false, &RequestOptions::default()),
    };
    let url = chat_endpoint(resolved.protocol, &base_url);
    let headers = auth_headers(resolved.protocol, &resolved.api_key)?;

    // Non-stream; response JSON. Dibatasi 60 detik.
    let value: Value = tauri::async_runtime::block_on(async {
        let resp = http
            .post(&url)
            .headers(headers)
            .timeout(std::time::Duration::from_secs(60))
            .json(&body)
            .send()
            .await
            .map_err(|e| AppError::network(format!("Evaluasi umpan balik gagal menghubungi provider: {e}")))?;
        let status = resp.status();
        let raw = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(status_error(status, &raw));
        }
        serde_json::from_str::<Value>(&raw).map_err(|_| AppError::new("provider", "Balasan provider saat evaluasi bukan JSON."))
    })?;

    let calls = extract_tool_calls(resolved.protocol, &value);
    let mut result = EvalResult { feedback_count: feedback.len(), ..Default::default() };

    // Terapkan panggilan tool: hanya update_profile, save_memory, delete_memory yang dikenal.
    for (name, args) in calls {
        match name.as_str() {
            "update_profile" => {
                let body_text = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
                let reason = args.get("reason").and_then(|v| v.as_str()).unwrap_or("Dari pola umpan balik pengguna").trim().to_string();
                if body_text.trim().is_empty() {
                    continue;
                }
                let saved = db.with(|conn| mem::set_profile(conn, body_text, &format!("Evaluasi umpan balik: {reason}"), "eval"))?;
                if saved.body.trim() != profile.body.trim() {
                    result.profile_changed = true;
                    result.profile_reason = Some(reason);
                }
            }
            "save_memory" => {
                let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("preference");
                let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
                let input = mem::MemoryInput { id: None, kind: kind.to_string(), content: content.to_string(), pinned: None };
                match db.with(|conn| mem::save_memory(conn, &input, "eval")) {
                    Ok((m, true)) => {
                        result.memories_saved += 1;
                        result.saved_memory_contents.push(m.content);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    Ok(result)
}

/// Ambil daftar (nama_tool, argumen_json) dari balasan non-stream OpenAI / Anthropic.
pub fn extract_tool_calls(protocol: Protocol, value: &Value) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    match protocol {
        Protocol::Openai => {
            if let Some(arr) = value.pointer("/choices/0/message/tool_calls").and_then(|a| a.as_array()) {
                for c in arr {
                    let name = c.pointer("/function/name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                    let args_raw = c.pointer("/function/arguments").and_then(|a| a.as_str()).unwrap_or("{}");
                    let args = serde_json::from_str::<Value>(args_raw).unwrap_or(json!({}));
                    if !name.is_empty() {
                        out.push((name, args));
                    }
                }
            }
        }
        Protocol::Anthropic => {
            if let Some(arr) = value.get("content").and_then(|a| a.as_array()) {
                for block in arr {
                    if block.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                        let name = block.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                        let args = block.get("input").cloned().unwrap_or(json!({}));
                        if !name.is_empty() {
                            out.push((name, args));
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> Db {
        let mut path = std::env::temp_dir();
        path.push(format!("homegpt-eval-test-{}.db", uuid::Uuid::new_v4()));
        let db = Db::open(&path).unwrap();
        db.with(|c| crate::db::migrate(c)).unwrap();
        db
    }

    #[test]
    fn eval_prompt_contains_profile_memories_and_feedback() {
        let feedback = vec![FeedbackEntry {
            message_id: "m1".into(),
            value: -1,
            note: Some("Terlalu panjang, saya minta ringkas".into()),
            user_text: "jelaskan async await".into(),
            assistant_text: "Async await adalah ... (panjang)".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
        }];
        let mems = vec![mem::MemoryDto {
            id: "x".into(), kind: "project".into(), content: "Proyek HomeGPT".into(), pinned: false, source: "ai".into(),
            created_at: String::new(), updated_at: String::new(), last_used_at: None, use_count: 0,
        }];
        let p = build_eval_prompt("## Gaya\n- Suka bahasa Indonesia", &mems, &feedback);
        assert!(p.contains("Suka bahasa Indonesia"));
        assert!(p.contains("Proyek HomeGPT"));
        assert!(p.contains("JEMPOL BAWAH"));
        assert!(p.contains("Terlalu panjang, saya minta ringkas"));
        assert!(p.contains("jelaskan async await"));
        // Profil kosong
        let p2 = build_eval_prompt("", &[], &feedback);
        assert!(p2.contains("(masih kosong)"));
        assert!(p2.contains("(belum ada)"));
    }

    #[test]
    fn extracts_tool_calls_both_protocols() {
        let openai = json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
            {"id":"c1","type":"function","function":{"name":"update_profile","arguments":"{\"body\":\"# Profil\\n- ringkas\",\"reason\":\"pola\"}"}},
            {"id":"c2","type":"function","function":{"name":"save_memory","arguments":"{\"kind\":\"preference\",\"content\":\"Suka jawaban singkat\"}"}}
        ]}}]});
        let calls = extract_tool_calls(Protocol::Openai, &openai);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "update_profile");
        assert_eq!(calls[0].1["body"], "# Profil\n- ringkas");
        assert_eq!(calls[1].0, "save_memory");

        let anthropic = json!({"content":[{"type":"text","text":"..."},{"type":"tool_use","id":"t1","name":"update_profile","input":{"body":"# Profil","reason":"x"}}]});
        let calls = extract_tool_calls(Protocol::Anthropic, &anthropic);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "update_profile");
        assert_eq!(calls[0].1["body"], "# Profil");

        // Tanpa tool call → kosong
        assert!(extract_tool_calls(Protocol::Openai, &json!({"choices":[{"message":{"content":"Tidak ada perubahan"}}]})).is_empty());
    }

    #[test]
    fn feedback_query_pairs_assistant_with_previous_user() {
        let db = temp_db();
        db.with(|conn| {
            conn.execute("INSERT INTO sessions (id, title, created_at, updated_at) VALUES ('s','t','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z')", [])?;
            crate::chat::store::insert_message(conn, "s", "user", "u1")?;
            crate::chat::store::append_part(conn, "u1", "text", "Apa itu closure?", None, None, None)?;
            crate::chat::store::insert_message(conn, "s", "assistant", "a1")?;
            crate::chat::store::append_part(conn, "a1", "text", "Closure adalah fungsi yang menangkap variabel sekitarnya.", None, None, None)?;
            crate::chat::store::insert_message(conn, "s", "user", "u2")?;
            crate::chat::store::append_part(conn, "u2", "text", "Contoh kode dong", None, None, None)?;
            crate::chat::store::insert_message(conn, "s", "assistant", "a2")?;
            crate::chat::store::append_part(conn, "a2", "text", "```js\nfunction counter() {}\n```", None, None, None)?;
            conn.execute("UPDATE messages SET feedback = -1, feedback_note = 'kurang contoh' WHERE id = 'a1'", [])?;
            conn.execute("UPDATE messages SET feedback = 1 WHERE id = 'a2'", [])?;
            Ok(())
        })
        .unwrap();
        let fb = db.with(|conn| recent_feedback(conn, 10)).unwrap();
        assert_eq!(fb.len(), 2);
        // Terbaru dulu: a2 (jempol atas, tanpa catatan) lalu a1 (jempol bawah)
        assert_eq!(fb[0].message_id, "a2");
        assert_eq!(fb[0].value, 1);
        assert_eq!(fb[0].user_text, "Contoh kode dong");
        assert!(fb[0].assistant_text.contains("function counter"));
        assert_eq!(fb[1].message_id, "a1");
        assert_eq!(fb[1].note.as_deref(), Some("kurang contoh"));
        assert_eq!(fb[1].user_text, "Apa itu closure?");
    }

    #[test]
    fn eval_end_to_end_applies_profile_and_memory_updates() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls2 = calls.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut socket) = stream else { break };
                let calls = calls2.clone();
                std::thread::spawn(move || {
                    let mut buf = [0u8; 65536];
                    let n = socket.read(&mut buf).unwrap_or(0);
                    if n == 0 { return; }
                    let idx = calls.fetch_add(1, Ordering::SeqCst) + 1;
                    // Panggilan pertama: perbarui profil + simpan memori. Panggilan kedua: tidak ada perubahan.
                    let body = if idx == 1 {
                        json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                            {"id":"c1","type":"function","function":{"name":"update_profile","arguments":json!({"body":"## Gaya jawaban\n- Suka jawaban singkat dan langsung ke inti","reason":"Pengguna berulang kali minta ringkas"}).to_string()}},
                            {"id":"c2","type":"function","function":{"name":"save_memory","arguments":json!({"kind":"preference","content":"Pengguna menyukai jawaban singkat dan langsung ke inti"}).to_string()}}
                        ]}}]})
                    } else {
                        json!({"choices":[{"message":{"role":"assistant","content":"Tidak ada perubahan"}}]})
                    };
                    let s = body.to_string();
                    let resp = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", s.len(), s);
                    let _ = socket.write_all(resp.as_bytes());
                });
            }
        });

        let db = temp_db();
        db.with(|conn| { conn.execute("INSERT INTO sessions (id, title, created_at, updated_at) VALUES ('s','t','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z')", []).map_err(|e| crate::error::AppError::new("db", e.to_string()))?; Ok(()) }).unwrap();
        crate::providers::store::save_provider(&db, crate::providers::types::ProviderInput {
            id: None, name: "Mock".into(), protocol: "openai".into(), base_url: format!("http://{addr}/v1"), api_key: Some("sk-test".into()),
            models: vec![crate::providers::types::ModelInput { id: None, model_id: "mock-gpt-4o".into(), display_name: None, context_window: 128_000, max_output: 4096, supports_vision: None }],
        }).map_err(|e| e.message).unwrap();
        db.with(|conn| {
            crate::chat::store::insert_message(conn, "s", "user", "u1")?;
            crate::chat::store::append_part(conn, "u1", "text", "jelaskan async", None, None, None)?;
            crate::chat::store::insert_message(conn, "s", "assistant", "a1")?;
            crate::chat::store::append_part(conn, "a1", "text", "Jawaban panjang sekali...", None, None, Some("done"))?;
            conn.execute("UPDATE messages SET feedback = -1, feedback_note = 'terlalu panjang, ringkas saja' WHERE id = 'a1'", [])?;
            Ok(())
        }).map_err(|e| e.message).unwrap();

        let http = reqwest::Client::new();
        let r1 = run_feedback_eval(&db, &http, None).expect("evaluasi pertama");
        assert!(r1.profile_changed);
        assert_eq!(r1.memories_saved, 1);
        assert_eq!(r1.feedback_count, 1);
        let prof = db.with(|c| mem::get_profile(c)).unwrap();
        assert!(prof.body.contains("Suka jawaban singkat"));
        let mems = db.with(|c| mem::list_memories(c)).unwrap();
        assert_eq!(mems.len(), 1);
        assert_eq!(mems[0].source, "eval");
        let versions = db.with(|c| mem::list_profile_versions(c)).unwrap();
        assert_eq!(versions.len(), 1);

        // Evaluasi kedua: model tidak memanggil tool → tidak ada perubahan.
        let r2 = run_feedback_eval(&db, &http, None).expect("evaluasi kedua");
        assert!(!r2.profile_changed);
        assert_eq!(r2.memories_saved, 0);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}
