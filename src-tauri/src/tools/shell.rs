//! Tool terminal (PowerShell / cmd) dengan timeout, batas output, pembatalan,
//! dan pembunuhan seluruh process tree saat Stop ditekan.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use serde_json::{json, Value};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::tools::policy::{resolve_path, Access, Decision};
use crate::tools::{ToolCtx, ToolError, ToolOutcome};

const MAX_OUTPUT_BYTES: usize = 40 * 1024;
const HARD_TIMEOUT_CAP_S: u64 = 900;
const DEFAULT_TIMEOUT_S: u64 = 120;

#[cfg(windows)]
fn no_window(cmd: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(windows)]
fn no_window_std(cmd: &mut std::process::Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn no_window(_cmd: &mut Command) {}

/// Proses latar yang masih berjalan (mis. dev server): bisa di-poll dan di-kill.
#[allow(dead_code)]
pub struct ProcessEntry {
    pub id: String,
    pub pid: u32,
    pub session_id: String,
    pub command: String,
    pub output: Arc<Mutex<String>>,
    pub done: Arc<AtomicBool>,
    pub exit_code: Arc<Mutex<Option<i32>>>,
    pub child: Arc<Mutex<Option<tokio::process::Child>>>,
}

#[derive(Default, Clone)]
pub struct ProcessRegistry(pub Arc<Mutex<HashMap<String, ProcessEntry>>>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    PowerShell,
    Cmd,
}

impl Shell {
    fn parse(raw: Option<&str>) -> Result<Shell, ToolError> {
        match raw.unwrap_or("powershell").to_ascii_lowercase().as_str() {
            "powershell" | "pwsh" | "ps" => Ok(Shell::PowerShell),
            "cmd" => Ok(Shell::Cmd),
            other => Err(ToolError::new("validation", format!("Shell tidak dikenal: {other}. Pakai 'powershell' atau 'cmd'."))),
        }
    }

    fn program(self) -> (&'static str, Vec<&'static str>) {
        match self {
            Shell::PowerShell => (
                "powershell.exe",
                vec!["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command"],
            ),
            Shell::Cmd => ("cmd.exe", vec!["/D", "/C"]),
        }
    }
}

/// Argumen terakhir PowerShell: bungkus skrip supaya UTF-8 dan exit code benar.
fn wrap_script(command: &str) -> String {
    format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $OutputEncoding = [System.Text.Encoding]::UTF8; $ErrorActionPreference = 'Continue'; & {{ {} }}; exit $LASTEXITCODE",
        command
    )
}

/// Jalankan command sekali (blocking sampai selesai/timeout/cancel) dan kembalikan output terbatas.
pub async fn run_command(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let command = args.get("command").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if command.is_empty() {
        return Err(ToolError::new("validation", "Field 'command' wajib diisi."));
    }
    if command.len() > 16_000 {
        return Err(ToolError::new("validation", "Perintah terlalu panjang."));
    }
    let shell = Shell::parse(args.get("shell").and_then(|v| v.as_str()))?;
    let timeout_s = args
        .get("timeout_s")
        .and_then(|v| v.as_u64())
        .unwrap_or(DEFAULT_TIMEOUT_S)
        .clamp(1, HARD_TIMEOUT_CAP_S);

    // cwd default = folder kerja
    let cwd_raw = args.get("cwd").and_then(|v| v.as_str()).unwrap_or("").trim();
    let cwd: PathBuf = if cwd_raw.is_empty() {
        ctx.cwd.clone()
    } else {
        let resolved = resolve_path(&ctx.cwd, cwd_raw).map_err(|e| ToolError::new("validation", e))?;
        match ctx.policy.check(&resolved, Access::Exec) {
            Decision::Allow => resolved,
            Decision::Deny => {
                return Err(ToolError::new("denied", "Folder kerja perintah berada di lokasi yang dilindungi."));
            }
            Decision::Ask => {
                let ok = ctx.request_approval("Terminal di folder", &resolved.to_string_lossy()).await;
                if !ok {
                    return Err(ToolError::new("denied", "Pengguna tidak mengizinkan terminal di folder tersebut."));
                }
                resolved
            }
        }
    };
    if !cwd.is_dir() {
        return Err(ToolError::new("not_found", format!("Folder kerja tidak ada: {}", cwd.display())));
    }

    // Cek path yang disebut di command.
    for raw in crate::tools::policy::mentioned_paths(&command) {
        let resolved = resolve_path(&cwd, &raw).map_err(|e| ToolError::new("validation", e))?;
        match ctx.policy.check(&resolved, Access::Exec) {
            Decision::Deny => {
                return Err(ToolError::new(
                    "denied",
                    format!("Perintah ditolak: menyebut lokasi sistem yang dilindungi ({}).", resolved.display()),
                ));
            }
            Decision::Allow => {}
            Decision::Ask => {
                let ok = ctx.request_approval("Terminal menyentuh path", &resolved.to_string_lossy()).await;
                if !ok {
                    return Err(ToolError::new(
                        "denied",
                        format!("Pengguna tidak mengizinkan perintah menyentuh {}.", resolved.display()),
                    ));
                }
            }
        }
    }

    let (program, base_args) = shell.program();
    let mut cmd = Command::new(program);
    no_window(&mut cmd);
    for a in &base_args {
        cmd.arg(a);
    }
    match shell {
        Shell::PowerShell => {
            cmd.arg(wrap_script(&command));
        }
        Shell::Cmd => {
            cmd.arg(&command);
        }
    }
    cmd.current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let started = std::time::Instant::now();
    let mut child = cmd.spawn().map_err(|e| ToolError::new("io", format!("Gagal menjalankan {program}: {e}")))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let out_buf = Arc::new(Mutex::new(String::new()));
    let mut tasks = Vec::new();
    if let Some(mut so) = stdout {
        let buf = out_buf.clone();
        tasks.push(tokio::spawn(async move {
            let mut chunk = [0u8; 4096];
            loop {
                match so.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => push_capped(&buf, &String::from_utf8_lossy(&chunk[..n])),
                }
            }
        }));
    }
    if let Some(mut se) = stderr {
        let buf = out_buf.clone();
        tasks.push(tokio::spawn(async move {
            let mut chunk = [0u8; 4096];
            loop {
                match se.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => push_capped(&buf, &String::from_utf8_lossy(&chunk[..n])),
                }
            }
        }));
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_s);
    let mut timed_out = false;
    let mut cancelled = false;
    let status = loop {
        if ctx.cancelled() {
            cancelled = true;
            kill_tree(&mut child).await;
            break None;
        }
        match tokio::time::timeout(Duration::from_millis(200), child.wait()).await {
            Ok(Ok(st)) => break Some(st),
            Ok(Err(e)) => return Err(ToolError::new("io", format!("Gagal menunggu proses: {e}"))),
            Err(_) => {
                if tokio::time::Instant::now() >= deadline {
                    timed_out = true;
                    kill_tree(&mut child).await;
                    break None;
                }
            }
        }
    };
    for t in tasks {
        let _ = t.await;
    }
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let output = out_buf.lock().map(|s| s.clone()).unwrap_or_default();
    let exit_code: Option<i32> = status.as_ref().and_then(|s| s.code());

    let mut content = String::new();
    if !output.trim().is_empty() {
        content.push_str(output.trim_end());
        content.push('\n');
    } else {
        content.push_str("(tidak ada output)\n");
    }
    let mut flags = format!("[exit code: {} | {} ms]", exit_code.map(|c| c.to_string()).unwrap_or_else(|| "?".into()), elapsed_ms);
    if timed_out {
        flags.push_str(&format!(" | TIMEOUT setelah {timeout_s} detik; proses dihentikan"));
    }
    if cancelled {
        flags.push_str(" | DIHENTIKAN oleh pengguna");
    }
    content.push_str(&flags);

    let ok = exit_code == Some(0) && !timed_out && !cancelled;
    let cmd_short: String = command.lines().next().unwrap_or("").chars().take(60).collect();
    Ok(ToolOutcome {
        ok: true, // hasil tool selalu "berhasil dikirim"; sukses/gagal perintah ada di exit code
        content,
        preview: format!("$ {cmd_short}"),
        data: Some(json!({
            "kind": "command",
            "command": command,
            "cwd": cwd.to_string_lossy(),
            "shell": match shell { Shell::PowerShell => "powershell", Shell::Cmd => "cmd" },
            "exitCode": exit_code,
            "timedOut": timed_out,
            "cancelled": cancelled,
            "durationMs": elapsed_ms,
            "ok": ok,
        })),
        cancelled,
    })
}

fn push_capped(buf: &Arc<Mutex<String>>, s: &str) {
    if let Ok(mut b) = buf.lock() {
        if b.len() < MAX_OUTPUT_BYTES {
            b.push_str(s);
            if b.len() > MAX_OUTPUT_BYTES {
                // Potong di batas karakter aman: simpan awal + penanda.
                let mut cut = MAX_OUTPUT_BYTES;
                while cut > 0 && !b.is_char_boundary(cut) {
                    cut -= 1;
                }
                b.truncate(cut);
                b.push_str("\n[... output dipotong setelah 40 KB ...]\n");
            }
        }
    }
}

/// Bunuh proses beserta seluruh anak prosesnya (taskkill /T di Windows, killpg di Unix).
pub async fn kill_tree(child: &mut tokio::process::Child) {
    if let Some(pid) = child.id() {
        #[cfg(windows)]
        {
            let mut tk = Command::new("taskkill.exe");
            no_window(&mut tk);
            let _ = tk.args(["/PID", &pid.to_string(), "/T", "/F"]).output().await;
        }
        #[cfg(not(windows))]
        {
            let _ = Command::new("kill").args(["-9", &pid.to_string()]).output().await;
        }
    }
    let _ = child.kill().await;
}

/* ------------------------------ start_process ------------------------------ */

pub async fn start_process(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let command = args.get("command").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if command.is_empty() {
        return Err(ToolError::new("validation", "Field 'command' wajib diisi."));
    }
    let shell = Shell::parse(args.get("shell").and_then(|v| v.as_str()))?;
    let cwd_raw = args.get("cwd").and_then(|v| v.as_str()).unwrap_or("").trim();
    let cwd: PathBuf = if cwd_raw.is_empty() {
        ctx.cwd.clone()
    } else {
        let resolved = resolve_path(&ctx.cwd, cwd_raw).map_err(|e| ToolError::new("validation", e))?;
        match ctx.policy.check(&resolved, Access::Exec) {
            Decision::Allow => resolved,
            Decision::Deny => return Err(ToolError::new("denied", "Folder kerja proses berada di lokasi yang dilindungi.")),
            Decision::Ask => {
                if !ctx.request_approval("Proses latar di folder", &resolved.to_string_lossy()).await {
                    return Err(ToolError::new("denied", "Pengguna tidak mengizinkan proses di folder tersebut."));
                }
                resolved
            }
        }
    };
    for raw in crate::tools::policy::mentioned_paths(&command) {
        let resolved = resolve_path(&cwd, &raw).map_err(|e| ToolError::new("validation", e))?;
        match ctx.policy.check(&resolved, Access::Exec) {
            Decision::Deny => return Err(ToolError::new("denied", format!("Perintah ditolak: menyebut lokasi sistem yang dilindungi ({}).", resolved.display()))),
            Decision::Allow => {}
            Decision::Ask => {
                if !ctx.request_approval("Proses latar menyentuh path", &resolved.to_string_lossy()).await {
                    return Err(ToolError::new("denied", format!("Pengguna tidak mengizinkan perintah menyentuh {}.", resolved.display())));
                }
            }
        }
    }

    let (program, base_args) = shell.program();
    let mut cmd = Command::new(program);
    no_window(&mut cmd);
    for a in &base_args {
        cmd.arg(a);
    }
    match shell {
        Shell::PowerShell => {
            cmd.arg(wrap_script(&command));
        }
        Shell::Cmd => {
            cmd.arg(&command);
        }
    }
    cmd.current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(false);

    let mut child = cmd.spawn().map_err(|e| ToolError::new("io", format!("Gagal menjalankan {program}: {e}")))?;
    let pid = child.id().unwrap_or(0);
    let id = format!("proc_{}", &uuid::Uuid::new_v4().to_string()[..8]);
    let output = Arc::new(Mutex::new(String::new()));
    let done = Arc::new(AtomicBool::new(false));
    let exit_code = Arc::new(Mutex::new(None));

    // Baca stdout & stderr di task latar.
    if let Some(mut so) = child.stdout.take() {
        let buf = output.clone();
        tokio::spawn(async move {
            let mut chunk = [0u8; 2048];
            loop {
                match so.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => push_capped(&buf, &String::from_utf8_lossy(&chunk[..n])),
                }
            }
        });
    }
    if let Some(mut se) = child.stderr.take() {
        let buf = output.clone();
        tokio::spawn(async move {
            let mut chunk = [0u8; 2048];
            loop {
                match se.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => push_capped(&buf, &String::from_utf8_lossy(&chunk[..n])),
                }
            }
        });
    }

    {
        let mut reg = ctx.processes.0.lock().map_err(|_| ToolError::new("internal", "Registry proses tidak tersedia"))?;
        reg.insert(
            id.clone(),
            ProcessEntry {
                id: id.clone(),
                pid,
                session_id: ctx.session_id.to_string(),
                command: command.clone(),
                output: output.clone(),
                done: done.clone(),
                exit_code: exit_code.clone(),
                child: Arc::new(Mutex::new(Some(child))),
            },
        );
    }

    tokio::time::sleep(Duration::from_millis(350)).await;
    let initial = output.lock().map(|s| s.clone()).unwrap_or_default();
    let content = format!(
        "Proses dimulai di latar.\nprocess_id: {id}\npid: {pid}\ncommand: {command}\n\nOutput awal:\n{}",
        if initial.trim().is_empty() { "(belum ada output)" } else { initial.trim_end() }
    );
    Ok(ToolOutcome {
        ok: true,
        content,
        preview: format!("Mulai proses: {}", command.chars().take(50).collect::<String>()),
        data: Some(json!({"kind": "process", "processId": id, "pid": pid, "command": command})),
        cancelled: false,
    })
}

pub async fn poll_process(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let id = args.get("process_id").and_then(|v| v.as_str()).unwrap_or("");
    let wait_ms = args.get("wait_ms").and_then(|v| v.as_u64()).unwrap_or(0).min(30_000);
    let child_arc = {
        let reg = ctx.processes.0.lock().map_err(|_| ToolError::new("internal", "Registry proses tidak tersedia"))?;
        match reg.get(id) {
            Some(e) => e.child.clone(),
            None => return Err(ToolError::new("not_found", format!("Proses {id} tidak ditemukan."))),
        }
    };
    // Coba tunggu selesai (dengan batas wait_ms) lalu ambil status.
    let started = std::time::Instant::now();
    let mut status: Option<String> = None;
    loop {
        let mut guard = child_arc.lock().map_err(|_| ToolError::new("internal", "Proses tidak tersedia"))?;
        match guard.as_mut() {
            None => {
                status = Some("selesai".into());
                break;
            }
            Some(child) => match child.try_wait() {
                Ok(Some(st)) => {
                    let code = st.code();
                    *guard = None;
                    if let Ok(reg) = ctx.processes.0.lock() {
                        if let Some(e) = reg.get(id) {
                            e.done.store(true, Ordering::Relaxed);
                            if let Ok(mut ec) = e.exit_code.lock() {
                                *ec = code;
                            }
                        }
                    }
                    status = Some(format!("selesai (exit code {})", code.map(|c| c.to_string()).unwrap_or_else(|| "?".into())));
                    break;
                }
                Ok(None) => {}
                Err(e) => {
                    status = Some(format!("gagal memeriksa status: {e}"));
                    break;
                }
            },
        }
        drop(guard);
        if started.elapsed().as_millis() as u64 >= wait_ms {
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }

    let (output, done, exit_code) = {
        let reg = ctx.processes.0.lock().map_err(|_| ToolError::new("internal", "Registry proses tidak tersedia"))?;
        let e = reg.get(id).ok_or_else(|| ToolError::new("not_found", format!("Proses {id} tidak ditemukan.")))?;
        (
            e.output.lock().map(|s| s.clone()).unwrap_or_default(),
            e.done.load(Ordering::Relaxed),
            e.exit_code.lock().ok().and_then(|g| *g),
        )
    };
    let state = status.unwrap_or_else(|| if done { "selesai".into() } else { "masih berjalan".into() });
    let content = format!(
        "process_id: {id}\nstatus: {state}\nexit_code: {}\n\nOutput:\n{}",
        exit_code.map(|c| c.to_string()).unwrap_or_else(|| "-".into()),
        if output.trim().is_empty() { "(belum ada output)" } else { output.trim_end() }
    );
    Ok(ToolOutcome {
        ok: true,
        content,
        preview: format!("Status proses {id}: {state}"),
        data: Some(json!({"kind": "process_poll", "processId": id, "done": done, "exitCode": exit_code})),
        cancelled: false,
    })
}

pub async fn kill_process(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let id = args.get("process_id").and_then(|v| v.as_str()).unwrap_or("");
    let child_arc = {
        let reg = ctx.processes.0.lock().map_err(|_| ToolError::new("internal", "Registry proses tidak tersedia"))?;
        match reg.get(id) {
            Some(e) => e.child.clone(),
            None => return Err(ToolError::new("not_found", format!("Proses {id} tidak ditemukan."))),
        }
    };
    let mut guard = child_arc.lock().map_err(|_| ToolError::new("internal", "Proses tidak tersedia"))?;
    let mut was_running = false;
    if let Some(child) = guard.as_mut() {
        if child.try_wait().ok().flatten().is_none() {
            was_running = true;
            kill_tree(child).await;
        }
        *guard = None;
    }
    drop(guard);
    if let Ok(reg) = ctx.processes.0.lock() {
        if let Some(e) = reg.get(id) {
            e.done.store(true, Ordering::Relaxed);
        }
    }
    Ok(ToolOutcome {
        ok: true,
        content: if was_running {
            format!("Proses {id} dihentikan beserta seluruh proses anaknya.")
        } else {
            format!("Proses {id} sudah tidak berjalan.")
        },
        preview: format!("Hentikan proses {id}"),
        data: Some(json!({"kind": "process_kill", "processId": id})),
        cancelled: false,
    })
}

/// Hentikan semua proses latar milik sesi (dipanggil saat sesi dihapus).
pub fn kill_processes_for_session(reg: &ProcessRegistry, session_id: &str) {
    let entries: Vec<Arc<Mutex<Option<tokio::process::Child>>>> = {
        match reg.0.lock() {
            Ok(map) => map
                .iter()
                .filter(|(_, e)| e.session_id == session_id)
                .map(|(_, e)| e.child.clone())
                .collect(),
            Err(_) => return,
        }
    };
    // Bunuh langsung secara sinkron lewat taskkill supaya tidak bergantung runtime tempat pemanggil.
    for child in entries {
        if let Ok(mut guard) = child.lock() {
            if let Some(c) = guard.as_mut() {
                if let Ok(Some(_)) = c.try_wait() {
                    *guard = None;
                    continue;
                }
                if let Some(pid) = c.id() {
                    #[cfg(windows)]
                    {
                        let mut tk = std::process::Command::new("taskkill.exe");
                        no_window_std(&mut tk);
                        let _ = tk.args(["/PID", &pid.to_string(), "/T", "/F"]).output();
                    }
                    let _ = c.kill();
                }
                let _ = c.try_wait();
                *guard = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_parse_rules() {
        assert!(Shell::parse(None).is_ok());
        assert_eq!(Shell::parse(Some("cmd")).unwrap(), Shell::Cmd);
        assert_eq!(Shell::parse(Some("pwsh")).unwrap(), Shell::PowerShell);
        assert!(Shell::parse(Some("bash")).is_err());
    }

    #[test]
    fn output_is_capped_with_marker() {
        let buf = Arc::new(Mutex::new(String::new()));
        for _ in 0..2000 {
            push_capped(&buf, &"x".repeat(100));
        }
        let s = buf.lock().unwrap();
        assert!(s.len() < MAX_OUTPUT_BYTES + 200);
        assert!(s.contains("output dipotong"));
    }
}


