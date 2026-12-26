//! Agent loop: kirim pesan user â†’ model boleh meminta tool â†’ tool dijalankan â†’ hasilnya
//! dikirim balik ke model â†’ ulang sampai jawaban final atau batas iterasi.
//!
//! Penyimpanan: satu pesan `assistant` per giliran, berisi bagian berurutan
//! reasoning / text / tool_call / tool_result / text lanjutan. Saat mengirim ke provider,
//! `chat::messages::load_history` memecahnya kembali menjadi giliran assistant+tool yang
//! sesuai dengan format API.
//!
//! Event yang dipancarkan:
//! - `chat:step` {sessionId, messageId, step}
//! - `chat:delta` / `chat:reasoning` {sessionId, messageId, textId, text}
//! - `chat:toolcall` {sessionId, messageId, partId, callId, tool, args}
//! - `chat:toolresult` {sessionId, messageId, partId, callId, tool, ok, preview, output, data}
//! - `chat:toolupdate` {partId, ...} (mis. proses latar selesai)
//! - `chat:todos` {sessionId, todos}
//! - `tool:approve` {requestId, sessionId, action, target} + `tool:approve:done` {requestId}
//! - `chat:done`, `chat:error`

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::params;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::chat::messages::{load_history, HistoryItem};
use crate::chat::resolve::resolve_model;
use crate::chat::store as store;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::providers::chat_types::{ChatMessage, StreamSink, ToolCall};
use crate::providers::dialect::ToolSpec;
use crate::providers::stream::{stream_chat, StreamRequest};
use crate::providers::url::normalize_base_url;
use crate::tools::activity::ActivityInput;
use crate::tools::registry::{self, Approver, ToolCtx, ToolOutcome};
use crate::tools::shell::ProcessRegistry;
use crate::tools::Policy;

pub const MAX_ITERATIONS: usize = 24;

pub fn system_prompt(work_dir: &str) -> String {
    format!(
        "Kamu adalah HomeGPT, asisten AI di aplikasi desktop Windows milik pengguna. \
Jawab dengan bahasa yang sama seperti yang dipakai pengguna. Gunakan Markdown bila membantu \
(daftar, tabel, blok kode dengan nama bahasa). Jujur bila tidak tahu; jangan mengarang isi file, \
output perintah, atau fakta tentang komputer pengguna.

Kamu punya tool untuk bekerja langsung di komputer pengguna. Folder kerja aktif: {work_dir}
- Di dalam folder kerja: baca, tulis, edit, hapus (ke Recycle Bin), dan jalankan terminal bebas tanpa konfirmasi.
- Di luar folder kerja: membaca file pengguna boleh; menulis, menghapus, memindahkan, atau menjalankan \
terminal di luar folder kerja akan meminta izin pengguna (bisa ditolak). Lokasi sistem yang dilindungi selalu ditolak.
- Sebelum mengubah file yang sudah ada, baca dulu isinya. Untuk perubahan kecil pakai edit_file dengan teks 'old' \
yang persis sama dan unik. Jangan menebak isi file.
- Pilih tool yang paling spesifik: glob/grep untuk mencari, read_file untuk membaca, list_dir untuk melihat folder.
- Perintah terminal berjalan di PowerShell dan menunggu sampai selesai (timeout default 120 detik). Untuk server \
atau proses lama, pakai start_process lalu poll_process / kill_process.
- Untuk tugas yang butuh 3 langkah atau lebih, tulis rencana singkat lewat set_todos dan perbarui statusnya saat maju.
- Setelah tool dijalankan, periksa hasilnya. Kalau error, coba perbaiki pendekatanmu; jangan ulangi panggilan yang sama persis.
- Jangan menjalankan perintah destruktif yang tidak diminta pengguna. Jangan menghapus data di luar folder kerja tanpa izin.
- Saat selesai, jelaskan singkat apa yang dilakukan dan hasilnya, sebutkan file yang diubah dengan path-nya."
    )
}

/* ------------------------------- Runtime state ------------------------------ */

/// Flag pembatalan per sesi. Satu sesi hanya boleh punya satu giliran berjalan.
#[derive(Default, Clone)]
pub struct ChatRuntime(pub Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>);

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
    #[allow(dead_code)]
    pub fn flag_for(&self, session_id: &str) -> Option<Arc<AtomicBool>> {
        self.0.lock().ok().and_then(|m| m.get(session_id).cloned())
    }
}

/// Permintaan izin yang menunggu jawaban pengguna (event `tool:approve` â†’ command `tool_approve`).
#[derive(Default)]
pub struct ApprovalState(pub Mutex<HashMap<String, std::sync::mpsc::Sender<bool>>>);

impl ApprovalState {
    pub fn resolve(&self, request_id: &str, approved: bool) -> bool {
        if let Ok(mut map) = self.0.lock() {
            if let Some(tx) = map.remove(request_id) {
                let _ = tx.send(approved);
                return true;
            }
        }
        false
    }
}

fn make_approver(app: AppHandle, state: Arc<ApprovalState>, session_id: String, cancel: Arc<AtomicBool>) -> Approver {
    Arc::new(move |action: String, target: String| -> Result<bool, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = std::sync::mpsc::channel::<bool>();
        state
            .0
            .lock()
            .map_err(|_| "state approval tidak tersedia".to_string())?
            .insert(id.clone(), tx);
        let _ = app.emit(
            "tool:approve",
            json!({"requestId": id, "sessionId": session_id, "action": action, "target": target}),
        );
        // Tunggu jawaban maksimal 5 menit, atau berhenti bila dibatalkan.
        let deadline = std::time::Instant::now() + Duration::from_secs(300);
        let approved = loop {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(v) => break v,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if cancel.load(Ordering::Relaxed) || std::time::Instant::now() >= deadline {
                        break false;
                    }
                }
                Err(_) => break false,
            }
        };
        if let Ok(mut map) = state.0.lock() {
            map.remove(&id);
        }
        let _ = app.emit("tool:approve:done", json!({"requestId": id}));
        Ok(approved)
    })
}

/* --------------------------------- Emitter -------------------------------- */

/// Sink streaming: id bagian teks/reasoning untuk langkah sekarang dipegang di sini.
pub struct EmitterSink {
    pub app: AppHandle,
    pub session_id: String,
    pub message_id: String,
    pub text_id: Mutex<Option<String>>,
}

impl EmitterSink {
    pub fn set_text_id(&self, id: Option<String>) {
        if let Ok(mut g) = self.text_id.lock() {
            *g = id;
        }
    }
    fn emit(&self, event: &str, delta: &str) {
        let id = self.text_id.lock().ok().and_then(|g| g.clone()).unwrap_or_default();
        let _ = self.app.emit(
            event,
            json!({"sessionId": self.session_id, "messageId": self.message_id, "textId": id, "text": delta}),
        );
    }
}

impl StreamSink for EmitterSink {
    fn text(&self, delta: &str) {
        self.emit("chat:delta", delta);
    }
    fn reasoning(&self, delta: &str) {
        self.emit("chat:reasoning", delta);
    }
}

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ChatDone {
    pub session_id: String,
    pub message_id: String,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cancelled: bool,
    pub finish_reason: Option<String>,
    pub iterations: u32,
}

/// Semua yang dibutuhkan satu giliran.
pub struct TurnDeps<'a> {
    pub app: &'a AppHandle,
    pub db: &'a Db,
    pub http: &'a reqwest::Client,
    pub processes: &'a ProcessRegistry,
    pub approvals: Arc<ApprovalState>,
    pub confirm_dangerous: bool,
}

/* ---------------------------------- Runner -------------------------------- */

/// Jalankan satu giliran penuh lalu lepas flag sesi. Error dikembalikan & di-emit sebagai chat:error.
pub fn run_turn(
    deps: &TurnDeps<'_>,
    runtime: &ChatRuntime,
    session_id: &str,
    assistant_message_id: &str,
    cancel: Arc<AtomicBool>,
) -> AppResult<ChatDone> {
    let result = run_turn_inner(deps, session_id, assistant_message_id, cancel);
    runtime.finish(session_id);
    result
}

fn emit_error(app: &AppHandle, session_id: &str, message_id: &str, e: &AppError) {
    let _ = app.emit(
        "chat:error",
        json!({
            "sessionId": session_id,
            "messageId": message_id,
            "code": e.code,
            "message": e.message,
            "retryable": matches!(e.code.as_str(), "network" | "rate_limit" | "provider"),
        }),
    );
}

fn run_turn_inner(deps: &TurnDeps<'_>, session_id: &str, assistant_message_id: &str, cancel: Arc<AtomicBool>) -> AppResult<ChatDone> {
    let app = deps.app;
    let db = deps.db;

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
        let e = AppError::validation("Sesi ini sudah diarsipkan dan tidak bisa menerima pesan baru.");
        emit_error(app, session_id, assistant_message_id, &e);
        return Err(e);
    }

    let resolved = match resolve_model(db, &model_pk) {
        Ok(r) => r,
        Err(e) => {
            emit_error(app, session_id, assistant_message_id, &e);
            return Err(e);
        }
    };
    let base_url = normalize_base_url(resolved.protocol, &resolved.base_url)?;
    let max_output = crate::chat::tokens::effective_max_output(resolved.model.context_window, resolved.model.max_output);
    let context_window = resolved.model.context_window.max(1);

    let work_dir = db
        .with(|conn| {
            let v: Option<String> = conn
                .query_row("SELECT work_dir FROM sessions WHERE id = ?1", rusqlite::params![session_id], |r| r.get(0))
                .ok();
            Ok(v)
        })
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| read_setting(db, "work_dir"))
        .unwrap_or_else(|| dirs::home_dir().map(|h| h.to_string_lossy().to_string()).unwrap_or_else(|| ".".into()));
    let work_path = std::path::PathBuf::from(&work_dir);
    let policy = Policy::new(vec![work_path.clone()]);
    let approver = make_approver(app.clone(), deps.approvals.clone(), session_id.to_string(), cancel.clone());
    let ctx = ToolCtx {
        cwd: work_path.clone(),
        session_id,
        policy: &policy,
        processes: deps.processes,
        http: deps.http,
        db: Some(db),
        confirm_dangerous: deps.confirm_dangerous,
        approver: Some(approver),
        cancel: cancel.clone(),
    };

    let tool_specs: Vec<ToolSpec> = registry::specs()
        .into_iter()
        .map(|s| ToolSpec {
            name: s["name"].as_str().unwrap_or("").to_string(),
            description: s["description"].as_str().unwrap_or("").to_string(),
            parameters: s["parameters"].clone(),
        })
        .collect();

    let history: Vec<HistoryItem> = db.with(|conn| load_history(conn, session_id))?;
    if history.is_empty() {
        let e = AppError::validation("Tidak ada pesan untuk dikirim.");
        emit_error(app, session_id, assistant_message_id, &e);
        return Err(e);
    }
    let mut provider_msgs: Vec<ChatMessage> = history.into_iter().map(Into::into).collect();
    // Untuk provider: pesan pertama berisi ringkasan compact dikirim sebagai system tambahan
    // (bukan pesan user), supaya model memperlakukannya sebagai konteks, bukan perintah pengguna.
    let mut compact_context: Option<String> = None;
    let has_summary_head = db.with(|conn| crate::chat::store::session_has_compact_summary(conn, session_id))?;
    if has_summary_head {
        if let Some(first) = provider_msgs.first().cloned() {
            compact_context = Some(first.content);
            provider_msgs.remove(0);
        }
    }
    // Blok memori & profil pengguna (dari sesi sebelumnya). Memori yang diinjeksi ditandai dipakai.
    let (memory_block, used_memory_ids) = db.with(|conn| crate::memory::prompt_block(conn))?;
    if !used_memory_ids.is_empty() {
        let _ = db.with(|conn| crate::memory::touch_memories(conn, &used_memory_ids));
    }
    let memory_section = format!("{}{}", memory_block, crate::memory::MEMORY_GUIDANCE);

    let system = match &compact_context {
        Some(summary) => format!("{}\n{}{}", system_prompt(&work_dir), memory_section, summary),
        None => format!("{}\n{}", system_prompt(&work_dir), memory_section),
    };

    // Meter konteks: blokir SEBELUM memanggil provider bila prompt + reserved output tidak muat.
    // Ini juga berlaku di tengah agent loop (hasil tool bisa membuat prompt membengkak).
        let encoding_tok = crate::chat::tokens::encoding_for_model(&resolved.model.model_id);
        let mut calibration = db.with(|conn| Ok(crate::chat::tokens::load_calibration(conn, &model_pk)))?;

    let sink = EmitterSink {
        app: app.clone(),
        session_id: session_id.to_string(),
        message_id: assistant_message_id.to_string(),
        text_id: Mutex::new(None),
    };

    let mut iterations = 0u32;
    let mut final_input_tokens: Option<i64> = None;
    let mut final_output_tokens: Option<i64> = None;
    let mut finish_reason: Option<String> = None;

    loop {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if iterations as usize >= MAX_ITERATIONS {
            let note = format!("\n\n_(Batas {MAX_ITERATIONS} langkah tool tercapai. Minta lanjutkan bila perlu.)_");
            let pid = db.with(|conn| store::append_part(conn, assistant_message_id, "text", &note, None, None, Some("done")))?;
            sink.set_text_id(Some(pid));
            sink.text(&note);
            break;
        }
        iterations += 1;
        let _ = app.emit("chat:step", json!({"sessionId": session_id, "messageId": assistant_message_id, "step": iterations}));

        // ---- Meter konteks: hitung prompt + reserved output. Tidak muat → blokir dengan error "context_full". ----
        // Jangan hitung pesan assistant yang baris ini (kosong, baru dibuat); prompt berisi riwayat
        // sampai pesan terakhir yang sudah ada + semua langkah sebelum langkah ini.
        let raw_prompt = crate::chat::tokens::estimate_prompt_raw(encoding_tok, Some(&system), &provider_msgs, &tool_specs);
        let b = crate::chat::tokens::budget(raw_prompt, calibration, context_window, max_output);
        let pct = (((b.calibrated_estimate + max_output) as f64 / context_window as f64) * 100.0).clamp(0.0, 100.0);
        let _ = app.emit(
            "context:update",
            json!({
                "sessionId": session_id,
                "used": b.calibrated_estimate,
                "total": context_window,
                "reservedOutput": max_output,
                "percent": (pct * 10.0).round() / 10.0,
                "blocked": !b.fits,
            }),
        );
        if !b.fits {
            let e = AppError::new(
                "context_full",
                format!(
                    "Konteks penuh: perkiraan prompt {} token + output {} token melebihi context window {} token. Klik Compact untuk melanjutkan di sesi baru.",
                    b.calibrated_estimate, max_output, context_window
                ),
            );
            cleanup_empty_assistant(db, session_id, assistant_message_id);
            emit_error(app, session_id, assistant_message_id, &e);
            let _ = app.emit(
                "context:blocked",
                json!({"sessionId": session_id, "used": b.calibrated_estimate, "total": context_window}),
            );
            return Err(e);
        }

        // Id bagian untuk teks/reasoning langkah ini dibuat sebelum stream supaya delta pertamanya
        // langsung punya tujuan. Bagian kosong dibersihkan setelah stream selesai.
        let text_part_id = db.with(|conn| store::append_part(conn, assistant_message_id, "text", "", None, None, Some("streaming")))?;
        let reasoning_part_id =
            db.with(|conn| store::append_part(conn, assistant_message_id, "reasoning", "", None, None, Some("streaming")))?;

        // Reasoning dan teks bisa datang bergantian; id aktif dipilih oleh sink lewat dua field.
        let req = StreamRequest {
            protocol: resolved.protocol,
            base_url: &base_url,
            api_key: &resolved.api_key,
            model_id: &resolved.model.model_id,
            system: Some(&system),
            messages: &provider_msgs,
            tools: &tool_specs,
            max_output,
        };

        // Sink-aware: reasoning memakai id reasoning_part_id, teks memakai text_part_id.
        let step_sink = StepSink { sink: &sink, reasoning_id: reasoning_part_id.clone(), text_id: text_part_id.clone() };
        let completion = tauri::async_runtime::block_on(stream_chat(deps.http, &req, &step_sink, &cancel));

        let c = match completion {
            Ok(c) => c,
            Err(e) => {
                let _ = db.with(|conn| {
                    conn.execute("DELETE FROM parts WHERE id IN (?1, ?2) AND content = '' AND tool_status = 'streaming'", params![text_part_id, reasoning_part_id])?;
                    Ok(())
                });
                // Placeholder assistant hanya dihapus bila belum ada apa pun yang tersimpan (termasuk dari langkah tool sebelumnya).
                cleanup_empty_assistant(db, session_id, assistant_message_id);
                emit_error(app, session_id, assistant_message_id, &e);
                return Err(e);
            }
        };

        // Simpan isi bagian teks & reasoning langkah ini; bagian kosong dihapus.
        let saved = db.with(|conn| -> AppResult<(String, String)> {
            if c.reasoning.trim().is_empty() {
                conn.execute("DELETE FROM parts WHERE id = ?1", params![reasoning_part_id])?;
            } else {
                conn.execute(
                    "UPDATE parts SET content = ?1, tool_status = 'done' WHERE id = ?2",
                    params![c.reasoning, reasoning_part_id],
                )?;
                // Stream thinking tidak lagi berjalan di langkah ini; ui bisa menampilkan result.
                let _ = app.emit("chat:reasoning", json!({"sessionId": session_id, "messageId": assistant_message_id, "textId": reasoning_part_id, "text": "", "done": true}));
            }
            if c.text.is_empty() {
                conn.execute("DELETE FROM parts WHERE id = ?1", params![text_part_id])?;
            } else {
                conn.execute(
                    "UPDATE parts SET content = ?1, tool_status = 'done' WHERE id = ?2",
                    params![c.text, text_part_id],
                )?;
                let _ = app.emit("chat:delta", json!({"sessionId": session_id, "messageId": assistant_message_id, "textId": text_part_id, "text": "", "done": true}));
            }
            Ok((text_part_id.clone(), reasoning_part_id.clone()))
        })?;
        let _ = saved;
        if let Some(i) = c.input_tokens {
            final_input_tokens = Some(i);
            // Kalibrasi: bandingkan usage asli provider dengan estimasi mentah untuk prompt yang SAMA.
            calibration = db.with(|conn| {
                let raw_for_actual = crate::chat::tokens::estimate_prompt_raw(
                    encoding_tok,
                    Some(&system),
                    &provider_msgs,
                    &tool_specs,
                );
                Ok(crate::chat::tokens::update_calibration(conn, &model_pk, raw_for_actual, i))
            })?;
        }
        if let Some(o) = c.output_tokens {
            final_output_tokens = Some(final_output_tokens.unwrap_or(0) + o);
        }
        finish_reason = c.finish_reason.clone();
        let _ = db.with(|conn| store::finish_assistant_message(conn, assistant_message_id, final_input_tokens, c.output_tokens));

        let cancelled = c.cancelled;
        // Dihentikan sebelum model sempat menulis apa pun: beri catatan agar transkrip tidak kosong.
        if cancelled && c.text.is_empty() && c.reasoning.is_empty() && c.tool_calls.is_empty() && iterations == 1 {
            let note = "_(Dihentikan sebelum jawaban dimulai.)_";
            let pid = db.with(|conn| store::append_part(conn, assistant_message_id, "text", note, None, None, Some("done")))?;
            sink.set_text_id(Some(pid));
            sink.text(note);
            break;
        }
        if cancelled || c.tool_calls.is_empty() {
            if !cancelled && c.tool_calls.is_empty() && c.text.is_empty() && c.reasoning.is_empty() && iterations == 1 {
                // Model mengembalikan jawaban kosong total; biarkan pesan kosong ditandai selesai di bawah.
            }
            break;
        }

        // Model meminta tool: tambahkan pesan assistant (teks + tool_calls) ke riwayat request.
        provider_msgs.push(ChatMessage::assistant(c.text.clone(), c.tool_calls.clone()));

        let calls = c.tool_calls.clone();
        let mut outputs: Vec<(String, String)> = Vec::with_capacity(calls.len()); // (call_id, content)
        let mut idx = 0usize;
        while idx < calls.len() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let call = &calls[idx];
            if registry::is_read_only(&call.name) && idx + 1 < calls.len() && registry::is_read_only(&calls[idx + 1].name) {
                // Batch read-only berturut-turut (maks 4) dijalankan paralel.
                let mut batch = vec![call.clone()];
                let mut j = idx + 1;
                while j < calls.len() && registry::is_read_only(&calls[j].name) && batch.len() < 4 {
                    batch.push(calls[j].clone());
                    j += 1;
                }
                let results = run_batch_parallel(&ctx, &batch);
                for (call, outcome) in batch.iter().zip(results.into_iter()) {
                    record_tool(deps, session_id, assistant_message_id, call, &outcome);
                    outputs.push((call.id.clone(), outcome.content));
                }
                idx = j;
            } else {
                let call = &calls[idx];
                record_tool_call_start(deps, session_id, assistant_message_id, call);
                let outcome = run_single(&ctx, call, deps, session_id);
                record_tool_result(deps, session_id, assistant_message_id, call, &outcome);
                outputs.push((call.id.clone(), outcome.content));
                idx += 1;
            }
        }

        // Tool yang belum sempat jalan karena Stop.
        for call in calls.iter().skip(idx) {
            let outcome = ToolOutcome {
                ok: false,
                content: "Dihentikan oleh pengguna sebelum tool dijalankan.".into(),
                preview: "Dihentikan".into(),
                data: None,
                cancelled: true,
            };
            record_tool_call_start(deps, session_id, assistant_message_id, call);
            record_tool_result(deps, session_id, assistant_message_id, call, &outcome);
            outputs.push((call.id.clone(), outcome.content));
        }

        // Batasi total karakter hasil tool yang dikirim balik ke model.
        let budget = tool_output_budget(context_window, max_output);
        let mut used_chars = 0usize;
        for (call, (call_id, content)) in calls.iter().zip(outputs.into_iter()) {
            let mut text = content;
            if used_chars + text.len() > budget {
                text = format!(
                    "{}\n\n[... hasil tool terlalu panjang untuk konteks; baca ulang bagian yang perlu ...]",
                    text.chars().take(1500).collect::<String>()
                );
            }
            used_chars += text.len();
            provider_msgs.push(ChatMessage::tool_result(call_id, call.name.clone(), text));
        }

        if cancel.load(Ordering::Relaxed) {
            break;
        }
    }

    db.with(|conn| {
        store::finish_assistant_message(conn, assistant_message_id, final_input_tokens, final_output_tokens)?;
        store::touch_session(conn, session_id)?;
        Ok(())
    })?;

    let done = ChatDone {
        session_id: session_id.to_string(),
        message_id: assistant_message_id.to_string(),
        input_tokens: final_input_tokens,
        output_tokens: final_output_tokens,
        cancelled: cancel.load(Ordering::Relaxed),
        finish_reason,
        iterations,
    };
    let _ = app.emit("chat:done", &done);
    Ok(done)
}

/// Sink yang mengarahkan delta reasoning & teks ke id bagian masing-masing.
struct StepSink<'a> {
    sink: &'a EmitterSink,
    reasoning_id: String,
    text_id: String,
}

impl StreamSink for StepSink<'_> {
    fn text(&self, delta: &str) {
        let _ = self.sink.app.emit(
            "chat:delta",
            json!({"sessionId": self.sink.session_id, "messageId": self.sink.message_id, "textId": self.text_id, "text": delta}),
        );
    }
    fn reasoning(&self, delta: &str) {
        let _ = self.sink.app.emit(
            "chat:reasoning",
            json!({"sessionId": self.sink.session_id, "messageId": self.sink.message_id, "textId": self.reasoning_id, "text": delta}),
        );
    }
}

/* ------------------------------ eksekusi tool ----------------------------- */

/// Jalankan satu tool (mutasi atau read-only tunggal) dan emit startâ†’result.
fn run_single(ctx: &ToolCtx<'_>, call: &ToolCall, _deps: &TurnDeps<'_>, _session_id: &str) -> ToolOutcome {
    let args: Value = serde_json::from_str(&call.arguments).unwrap_or(Value::Null);
    tauri::async_runtime::block_on(registry::execute(ctx, &call.name, &args, None))
}

/// Jalankan batch tool read-only secara paralel; urutan hasil = urutan input.
fn run_batch_parallel(ctx: &ToolCtx<'_>, batch: &[ToolCall]) -> Vec<ToolOutcome> {
    tauri::async_runtime::block_on(async {
        let mut futs = Vec::new();
        for call in batch {
            let args: Value = serde_json::from_str(&call.arguments).unwrap_or(Value::Null);
            let name = call.name.clone();
            let ctx = ctx.clone();
            futs.push(async move { registry::execute(&ctx, &name, &args, None).await });
        }
        let mut out = Vec::with_capacity(futs.len());
        for f in futs {
            out.push(f.await);
        }
        out
    })
}

/// Untuk tool tunggal: tulis bagian tool_call & emit event start sebelum eksekusi.
fn record_tool_call_start(deps: &TurnDeps<'_>, session_id: &str, assistant_message_id: &str, call: &ToolCall) {
    let part_id = deps
        .db
        .with(|conn| store::append_part(conn, assistant_message_id, "tool_call", &call.arguments, Some(&call.id), Some(&call.name), Some("running")))
        .unwrap_or_else(|_| uuid::Uuid::new_v4().to_string());
    let args: Value = serde_json::from_str(&call.arguments).unwrap_or(Value::Null);
    let _ = deps.app.emit(
        "chat:toolcall",
        json!({
            "sessionId": session_id,
            "messageId": assistant_message_id,
            "partId": part_id,
            "callId": call.id,
            "tool": call.name,
            "args": args,
        }),
    );
}

/// Tulis hasil tool ke DB, catat aktivitas, emit event result/update.
fn record_tool_result(deps: &TurnDeps<'_>, session_id: &str, assistant_message_id: &str, call: &ToolCall, outcome: &ToolOutcome) {
    let app = deps.app;
    let db = deps.db;
    let status = if outcome.cancelled { "cancelled" } else if outcome.ok { "ok" } else { "error" };

    // Bagian tool_call terakhir dengan call_id + nama yang sama (dibuat oleh record_tool_call_start
    // atau oleh batch) kini ditandai selesai.
    let call_part_id: Option<String> = db
        .with(|conn| {
            let id: Option<String> = conn
                .query_row(
                    "SELECT id FROM parts WHERE message_id = ?1 AND kind = 'tool_call' AND tool_call_id = ?2 ORDER BY seq DESC LIMIT 1",
                    params![assistant_message_id, call.id],
                    |r| r.get(0),
                )
                .ok();
            Ok(id)
        })
        .ok()
        .flatten();

    let content_json = json!({
        "output": outcome.content,
        "preview": outcome.preview,
        "ok": outcome.ok,
        "data": outcome.data,
    })
    .to_string();

    let (call_id, result_id) = db
        .with(|conn| -> AppResult<(String, String)> {
            let cid = match call_part_id {
                Some(id) => {
                    conn.execute("UPDATE parts SET tool_status = ?1 WHERE id = ?2", params![status, id])?;
                    id
                }
                None => store::append_part(conn, assistant_message_id, "tool_call", &call.arguments, Some(&call.id), Some(&call.name), Some(status))?,
            };
            let rid = store::append_part(conn, assistant_message_id, "tool_result", &content_json, Some(&call.id), Some(&call.name), Some(status))?;
            Ok((cid, rid))
        })
        .unwrap_or_else(|_| (uuid::Uuid::new_v4().to_string(), uuid::Uuid::new_v4().to_string()));

    // Event: tool_call selesai berjalan + hasil tool siap ditampilkan.
    let args: Value = serde_json::from_str(&call.arguments).unwrap_or(Value::Null);
    let _ = app.emit(
        "chat:toolcall",
        json!({
            "sessionId": session_id,
            "messageId": assistant_message_id,
            "partId": call_id,
            "callId": call.id,
            "tool": call.name,
            "args": args,
            "status": status,
        }),
    );
    let data = outcome.data.clone();
    let _ = app.emit(
        "chat:toolresult",
        json!({
            "sessionId": session_id,
            "messageId": assistant_message_id,
            "resultPartId": result_id,
            "callPartId": call_id,
            "callId": call.id,
            "tool": call.name,
            "status": status,
            "ok": outcome.ok,
            "cancelled": outcome.cancelled,
            "preview": outcome.preview,
            "output": outcome.content,
            "data": data,
        }),
    );

    if matches!(call.name.as_str(), "read_file" | "write_file" | "edit_file" | "list_dir" | "glob" | "grep" | "create_dir" | "move_path" | "delete_path" | "run_command" | "start_process" | "kill_process") {
        let duration_ms = outcome
            .data
            .as_ref()
            .and_then(|d| d.get("durationMs").and_then(|v| v.as_i64()))
            .unwrap_or(0);
        let input = ActivityInput {
            session_id: Some(session_id.to_string()),
            tool: call.name.clone(),
            args_json: call.arguments.clone(),
            ok: outcome.ok,
            summary: outcome.preview.clone(),
            duration_ms,
        };
        let _ = crate::tools::activity::insert_activity(db, &input);
        let _ = app.emit("activity:changed", json!({"sessionId": session_id}));
    }
}

/// Untuk batch read-only: catat mulai + selesai sekaligus setelah hasil tersedia.
fn record_tool(deps: &TurnDeps<'_>, session_id: &str, assistant_message_id: &str, call: &ToolCall, outcome: &ToolOutcome) {
    record_tool_result(deps, session_id, assistant_message_id, call, outcome);
}

fn cleanup_empty_assistant(db: &Db, session_id: &str, message_id: &str) {
    let _ = db.with(|conn| -> AppResult<()> {
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM parts WHERE message_id = ?1", params![message_id], |r| r.get(0))?;
        let has_real_text: i64 = conn.query_row(
            "SELECT COUNT(*) FROM parts WHERE message_id = ?1 AND (length(content) > 0)",
            params![message_id],
            |r| r.get(0),
        )?;
        if n == 0 || has_real_text == 0 {
            conn.execute("DELETE FROM parts WHERE message_id = ?1", params![message_id])?;
            conn.execute("DELETE FROM messages WHERE id = ?1", params![message_id])?;
        } else {
            store::touch_session(conn, session_id)?;
        }
        Ok(())
    });
}

fn read_setting(db: &Db, key: &str) -> Option<String> {
    db.with(|conn| {
        let v: Option<String> = conn.query_row("SELECT value FROM settings WHERE key = ?1", params![key], |r| r.get(0)).ok();
        Ok(v)
    })
    .ok()
    .flatten()
    .filter(|s| !s.trim().is_empty())
}

/// Anggaran total karakter hasil tool yang dikirim ke model per langkah.
fn tool_output_budget(context_window: i64, max_output: i64) -> usize {
    let usable = (context_window - max_output).max(2_000) as usize;
    (usable * 4 * 40 / 100).max(8_000)
}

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

    #[test]
    fn approval_state_resolves_waiters() {
        let state = ApprovalState::default();
        let (tx, rx) = std::sync::mpsc::channel::<bool>();
        state.0.lock().unwrap().insert("r1".into(), tx);
        assert!(state.resolve("r1", true));
        assert_eq!(rx.recv().unwrap(), true);
        assert!(!state.resolve("r1", true));
    }

    #[test]
    fn tool_budget_scales_with_context() {
        assert!(tool_output_budget(128_000, 8_192) > 100_000);
        assert!(tool_output_budget(4_000, 1_000) >= 8_000);
    }

    #[test]
    fn system_prompt_mentions_work_dir_and_tools() {
        let p = system_prompt(r"D:\Project");
        assert!(p.contains(r"D:\Project"));
        assert!(p.contains("edit_file"));
        assert!(p.contains("start_process"));
    }
}


