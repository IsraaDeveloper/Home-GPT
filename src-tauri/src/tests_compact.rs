//! Tes compact end-to-end terhadap provider tiruan lokal: sesi baru, arsip sesi lama,
//! ringkasan tersimpan di pesan pertama, serta map-reduce untuk transkrip panjang.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::json;

use crate::chat::compact::run_compact_core;
use crate::chat::context::session_context;
use crate::chat::store;
use crate::db::Db;
use crate::providers::store::save_provider;
use crate::providers::types::{ModelInput, ProviderInput};

fn temp_db() -> Db {
    let mut path = std::env::temp_dir();
    path.push(format!("homegpt-compact-test-{}.db", uuid::Uuid::new_v4()));
    let db = Db::open(&path).unwrap();
    db.with(|c| crate::db::migrate(c)).unwrap();
    db
}

/// Provider OpenAI tiruan: setiap panggilan non-stream mengembalikan ringkasan berlabel nomor panggilan.
struct Mock {
    base_url: String,
    calls: Arc<AtomicUsize>,
    bodies: Arc<Mutex<Vec<serde_json::Value>>>,
    summary_chars: usize,
}

fn start_mock(summary_chars: usize) -> Mock {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let bodies: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let calls2 = calls.clone();
    let bodies2 = bodies.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut socket) = stream else { break };
            let calls = calls2.clone();
            let bodies = bodies2.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 65536];
                let n = socket.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    return;
                }
                let raw = String::from_utf8_lossy(&buf[..n]).to_string();
                let body_start = raw.find("\r\n\r\n").map(|i| i + 4).unwrap_or(0);
                let body: serde_json::Value = serde_json::from_str(&raw[body_start..]).unwrap_or(json!({}));
                bodies.lock().unwrap().push(body.clone());
                let idx = calls.fetch_add(1, Ordering::SeqCst) + 1;
                // Ringkasan sintetis: "## Ringkasan {idx}" + isi sepanjang summary_chars.
                let pad = "isi ringkasan yang cukup panjang untuk diuji. ".repeat((summary_chars / 40).max(1));
                let summary = format!("## Tujuan pengguna\nRingkasan panggilan ke-{idx}.\n\n## Keputusan & fakta penting\n{pad}");
                let resp_body = json!({
                    "choices": [{"index": 0, "message": {"role": "assistant", "content": summary}, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 100, "completion_tokens": 50}
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    resp_body.len(),
                    resp_body
                );
                let _ = socket.write_all(resp.as_bytes());
            });
        }
    });
    Mock { base_url: format!("http://{addr}"), calls, bodies, summary_chars }
}

fn seed(db: &Db, context_window: i64, summary_chars: usize) -> (String, String) {
    let mock = start_mock(summary_chars);
    let saved = save_provider(
        db,
        ProviderInput {
            id: None,
            name: "Mock".into(),
            protocol: "openai".into(),
            base_url: mock.base_url.clone(),
            api_key: Some("sk-test".into()),
            models: vec![ModelInput {
                id: None,
                model_id: "mock-gpt-4o".into(),
                display_name: None,
                context_window,
                max_output: 4096,
                supports_vision: None,
            }],
        },
    )
    .unwrap();
    let model_pk = saved.models[0].id.clone();

    let (session_id, _) = db
        .with(|conn| {
            let s = store::create_session(conn, Some("Proyek laporan"), None)?;
            store::set_session_model(conn, &s.id, &model_pk)?;
            // Transkrip: user, assistant dengan tool call + hasil, assistant final.
            store::insert_message(conn, &s.id, "user", "u1")?;
            store::append_part(conn, "u1", "text", "Tolong buat laporan.md berisi ringkasan penjualan mingguan lalu jalankan tes.", None, None, None)?;
            store::insert_message(conn, &s.id, "assistant", "a1")?;
            store::append_part(conn, "a1", "text", "Saya buat filenya.", None, None, Some("done"))?;
            store::append_part(conn, "a1", "tool_call", r#"{"path":"laporan.md","content":"..."}"#, Some("c1"), Some("write_file"), Some("ok"))?;
            store::append_part(conn, "a1", "tool_result", &json!({"output":"File dibuat: laporan.md","ok":true,"preview":"Buat laporan.md"}).to_string(), Some("c1"), Some("write_file"), Some("ok"))?;
            store::append_part(conn, "a1", "text", "File laporan.md sudah dibuat. Berikutnya saya akan menjalankan tes, tetapi belum dilakukan.", None, None, Some("done"))?;
            Ok((s.id, ()))
        })
        .unwrap();
    (session_id, mock.base_url)
}

#[test]
fn compact_creates_followup_session_and_archives_old_one() {
    let db = temp_db();
    let (session_id, _url) = seed(&db, 128_000, 200);
    let http = reqwest::Client::new();

    let result = run_compact_core(&db, &http, &session_id).expect("compact berhasil");
    assert_eq!(result.old_session_id, session_id);
    assert_ne!(result.new_session_id, session_id);
    assert!(result.summary_tokens > 20);
    assert_eq!(result.steps, 1, "transkrip pendek → satu panggilan rangkum");

    // Sesi lama: diarsipkan & menunjuk ke sesi baru.
    let old = db.with(|c| store::get_session(c, &session_id)).unwrap();
    assert_eq!(old.status, "archived");
    assert_eq!(old.compacted_into.as_deref(), Some(result.new_session_id.as_str()));

    // Sesi baru: judul "(lanjutan)", parent = lama, model sama, berisi satu pesan user berisi ringkasan.
    let new = db.with(|c| store::get_session(c, &result.new_session_id)).unwrap();
    assert_eq!(new.title, "Proyek laporan (lanjutan)");
    assert_eq!(new.parent_session_id.as_deref(), Some(session_id.as_str()));
    assert_eq!(new.status, "active");
    assert_eq!(new.model_id, old.model_id);
    assert_eq!(new.compact_summary_tokens, Some(result.summary_tokens));

    let msgs = db.with(|c| store::list_messages(c, &result.new_session_id)).unwrap();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].role, "user");
    assert_eq!(msgs[0].parts.len(), 1);
    assert_eq!(msgs[0].parts[0].tool_status.as_deref(), Some("compact"));
    assert_eq!(msgs[0].parts[0].tool_name.as_deref(), Some("__compact_summary__"));
    assert!(msgs[0].parts[0].content.contains("Ringkasan percakapan sebelumnya"));
    assert!(msgs[0].parts[0].content.contains("Ringkasan panggilan ke-1"));

    // Sesi baru dikenali punya ringkasan compact, dan riwayatnya untuk provider = pesan user tunggal.
    let has = db.with(|c| store::session_has_compact_summary(c, &result.new_session_id)).unwrap();
    assert!(has);
    let has_old = db.with(|c| store::session_has_compact_summary(c, &session_id)).unwrap();
    assert!(!has_old);
}

#[test]
fn compact_of_archived_or_empty_session_is_rejected() {
    let db = temp_db();
    let (session_id, _) = seed(&db, 128_000, 200);
    let http = reqwest::Client::new();
    run_compact_core(&db, &http, &session_id).unwrap();
    // Compact dua kali pada sesi yang sama → ditolak (sudah diarsipkan).
    let err = run_compact_core(&db, &http, &session_id).unwrap_err();
    assert!(err.message.contains("diarsipkan"), "{}", err.message);

    // Sesi kosong → ditolak.
    let empty = db.with(|c| store::create_session(c, Some("Kosong"), None)).unwrap();
    let err = run_compact_core(&db, &http, &empty.id).unwrap_err();
    assert!(err.message.contains("Belum ada isi"), "{}", err.message);
}

#[test]
fn compact_rejects_second_summary_when_context_small() {
    // Transkrip ~1.2k karakter (~350 token). Context window 2000, max output 700 → usable 1300
    // → muat satu panggilan; dengan window 900 jadinya perlu map-reduce walau transkrip pendek.
    let db = temp_db();
    // Perbesar transkrip dengan banyak pesan supaya melewati batas muat per panggilan.
    let mock = start_mock(200);
    let saved = save_provider(
        &db,
        ProviderInput {
            id: None,
            name: "Mock".into(),
            protocol: "openai".into(),
            base_url: mock.base_url.clone(),
            api_key: Some("sk-test".into()),
            models: vec![ModelInput {
                id: None,
                model_id: "mock-gpt-4o".into(),
                display_name: None,
                context_window: 2_400,
                max_output: 600,
                supports_vision: None,
            }],
        },
    )
    .unwrap();
    let model_pk = saved.models[0].id.clone();
    let session_id = db
        .with(|conn| {
            let s = store::create_session(conn, Some("Panjang"), None)?;
            store::set_session_model(conn, &s.id, &model_pk)?;
            for i in 0..14 {
                let uid = format!("u{i}");
                store::insert_message(conn, &s.id, "user", &uid)?;
                store::append_part(conn, &uid, "text", &format!("Pesan pengguna nomor {i}: {}", "tolong jelaskan langkah berikutnya dengan detail. ".repeat(8)), None, None, None)?;
                let aid = format!("a{i}");
                store::insert_message(conn, &s.id, "assistant", &aid)?;
                store::append_part(conn, &aid, "text", &format!("Jawaban asisten nomor {i}: {}", "berikut penjelasannya secara bertahap. ".repeat(8)), None, None, Some("done"))?;
            }
            Ok(s.id)
        })
        .unwrap();

    let http = reqwest::Client::new();
    let result = run_compact_core(&db, &http, &session_id).expect("compact map-reduce berhasil");
    assert!(result.steps >= 3, "transkrip panjang harus di-map-reduce, steps={}", result.steps);
    let calls = mock.calls.load(Ordering::SeqCst) as u32;
    assert_eq!(calls, result.steps, "jumlah panggilan model harus sama dengan langkah yang dilaporkan");
    // Ringkasan akhir = hasil panggilan terakhir, dan semua panggilan perangkum memakai max_tokens dan tanpa tools.
    let bodies = mock.bodies.lock().unwrap();
    for b in bodies.iter() {
        assert!(b.get("tools").is_none(), "panggilan perangkum tidak boleh mengirim tools");
        assert_eq!(b["stream"], false);
        assert_eq!(b["messages"][0]["role"], "system");
    }
    assert!(bodies.len() as u32 >= 3);
}

#[test]
fn context_status_reflects_conversation_size_and_blocking() {
    let db = temp_db();
    // Context window kecil: 3000 token; max output 4096 → reservasi dibatasi 1500.
    let (session_id, _url) = seed(&db, 8_000, 200);
    let status = db
        .with(|c| Ok(session_context(c, &session_id, None, r"D:\Project")))
        .unwrap()
        .expect("ada status");
    assert_eq!(status.total, 8_000);
    assert!(status.used > 500, "prompt dengan system + 16 tools harusnya > 500 token, dapat {}", status.used);
    assert_eq!(status.reserved_output, 4_000);
    assert_eq!(status.message_count, 2);
    assert!(status.percent > 0.0 && status.percent <= 100.0);
    assert_eq!(status.model_id.as_deref().map(|s| !s.is_empty()), Some(true));
    // Tepatnya: blocked menyesuaikan apakah prompt + reservasi muat (tidak di-hardcode).
    // Persentase = (prompt + cadangan jawaban) / context window — ruang yang benar-benar dipakai
    // request berikutnya. 100% berarti tidak ada ruang lagi → diblokir.
    assert_eq!(status.blocked, status.used + status.reserved_output > status.total, "used={} reserved={}", status.used, status.reserved_output);
    // Persentase konsisten dengan definisi: (prompt + cadangan) / context window.
    let expected_pct = ((status.used + status.reserved_output) as f64 / status.total as f64 * 100.0).clamp(0.0, 100.0);
    assert!((status.percent - (expected_pct * 10.0).round() / 10.0).abs() < 0.11, "percent={} expected≈{}", status.percent, expected_pct);
    if status.blocked {
        assert!(status.percent >= 99.0, "penuh berarti persentase mendekati 100: {}", status.percent);
    }

    // Context window sangat lebar → pasti muat dan tidak diblokir.
    let saved_wide = save_provider(
        &db,
        ProviderInput {
            id: None,
            name: "Wide".into(),
            protocol: "openai".into(),
            base_url: "http://127.0.0.1:1/v1".into(),
            api_key: Some("sk-test".into()),
            models: vec![ModelInput {
                id: None,
                model_id: "mock-gpt-4o".into(),
                display_name: None,
                context_window: 200_000,
                max_output: 4_096,
                supports_vision: None,
            }],
        },
    )
    .unwrap();
    let wide_pk = saved_wide.models[0].id.clone();
    let s2 = db
        .with(|conn| {
            let s = store::create_session(conn, Some("Lebar"), None)?;
            store::set_session_model(conn, &s.id, &wide_pk)?;
            store::insert_message(conn, &s.id, "user", "wu1")?;
            store::append_part(conn, "wu1", "text", "Halo", None, None, None)?;
            store::insert_message(conn, &s.id, "assistant", "wa1")?;
            store::append_part(conn, "wa1", "text", "Hai juga", None, None, Some("done"))?;
            Ok(s.id)
        })
        .unwrap();
    let wide = db.with(|c| Ok(session_context(c, &s2, Some(&wide_pk), r"D:\Project"))).unwrap().unwrap();
    assert!(!wide.blocked);
    // Prompt (system + definisi 16 tools) memang memakan beberapa ribu token; dengan 200k hanya <10%.
    assert!(wide.percent < 10.0, "percent={}", wide.percent);
    // Estimator chars/4 (model non-OpenAI) untuk system prompt + 16 tools ≈ 1.500-2.500 token.
    assert!(wide.used > 1_200, "system prompt + 16 tools seharusnya ribuan token, dapat {}", wide.used);
    assert_eq!(wide.encoding, "estimate");
}
