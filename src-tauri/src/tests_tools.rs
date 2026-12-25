//! Tes integrasi tool: filesystem, terminal, dan guardrail izin.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde_json::json;

use crate::tools::registry::{execute, ToolCtx};
use crate::tools::shell::ProcessRegistry;
use crate::tools::Policy;

struct Sandbox {
    root: PathBuf,
    policy: Policy,
    processes: ProcessRegistry,
    http: reqwest::Client,
    approved: Arc<Mutex<Vec<String>>>,
    approve_answer: Arc<Mutex<bool>>,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("homegpt-tools-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        Self {
            policy: Policy::new(vec![root.clone()]),
            root,
            processes: ProcessRegistry::default(),
            http: reqwest::Client::new(),
            approved: Arc::new(Mutex::new(Vec::new())),
            approve_answer: Arc::new(Mutex::new(true)),
        }
    }

    fn ctx(&self) -> ToolCtx<'_> {
        let approved = self.approved.clone();
        let answer = self.approve_answer.clone();
        ToolCtx {
            cwd: self.root.clone(),
            session_id: "test-session",
            policy: &self.policy,
            processes: &self.processes,
            http: &self.http,
            db: None,
            confirm_dangerous: false,
            approver: Some(Arc::new(move |action: String, target: String| {
                approved.lock().unwrap().push(format!("{action}|{target}"));
                Ok(*answer.lock().unwrap())
            })),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

fn run(sb: &Sandbox, name: &str, args: serde_json::Value) -> crate::tools::registry::ToolOutcome {
    let ctx = sb.ctx();
    tauri::async_runtime::block_on(execute(&ctx, name, &args, None))
}

#[test]
fn write_read_edit_roundtrip() {
    let sb = Sandbox::new("roundtrip");
    // write_file membuat folder induk
    let out = run(&sb, "write_file", json!({"path": "src/app.txt", "content": "baris satu\nbaris dua\nbaris tiga\n"}));
    assert!(out.ok, "{}", out.content);
    assert!(sb.root.join("src").join("app.txt").exists());

    // read_file memberi nomor baris
    let out = run(&sb, "read_file", json!({"path": "src/app.txt"}));
    assert!(out.ok);
    assert!(out.content.contains("    1  baris satu"));
    assert!(out.content.contains("    3  baris tiga"));
    assert!(!out.content.contains("[terpotong"));

    // offset & limit = nomor baris
    let out = run(&sb, "read_file", json!({"path": "src/app.txt", "offset": 2, "limit": 1}));
    assert!(out.content.contains("    2  baris dua"));
    assert!(!out.content.contains("baris satu"));
    assert!(!out.content.contains("baris tiga"));
    assert!(out.content.contains("offset=3"));

    // edit_file mengganti teks dan mengembalikan diff terstruktur
    let out = run(&sb, "edit_file", json!({"path": "src/app.txt", "old": "baris dua", "new": "BARIS DUA"}));
    assert!(out.ok, "{}", out.content);
    let diff = out.data.as_ref().unwrap()["diff"].as_array().unwrap();
    let kinds: Vec<&str> = diff.iter().map(|d| d["kind"].as_str().unwrap()).collect();
    assert!(kinds.contains(&"+"));
    assert!(kinds.contains(&"-"));
    assert_eq!(out.data.as_ref().unwrap()["added"], 1);
    assert_eq!(out.data.as_ref().unwrap()["removed"], 1);
    let isi = std::fs::read_to_string(sb.root.join("src").join("app.txt")).unwrap();
    assert!(isi.contains("BARIS DUA"));
    assert!(!isi.contains("baris dua"));

    // edit_file: teks tidak ditemukan â†’ error yang jelas, file tidak berubah
    let out = run(&sb, "edit_file", json!({"path": "src/app.txt", "old": "tidak ada", "new": "x"}));
    assert!(!out.ok);
    assert!(out.content.contains("tidak ditemukan"), "{}", out.content);
    assert!(std::fs::read_to_string(sb.root.join("src").join("app.txt")).unwrap().contains("BARIS DUA"));

    // edit_file: teks muncul dua kali tanpa replaceAll â†’ ditolak
    run(&sb, "write_file", json!({"path": "dup.txt", "content": "sama\nsama\n"}));
    let out = run(&sb, "edit_file", json!({"path": "dup.txt", "old": "sama", "new": "beda"}));
    assert!(!out.ok);
    assert!(out.content.contains("muncul 2 kali"), "{}", out.content);
    let out = run(&sb, "edit_file", json!({"path": "dup.txt", "old": "sama", "new": "beda", "replaceAll": true}));
    assert!(out.ok);
    assert_eq!(std::fs::read_to_string(sb.root.join("dup.txt")).unwrap(), "beda\nbeda\n");
}

#[test]
fn edit_file_preserves_crlf() {
    let sb = Sandbox::new("crlf");
    std::fs::write(sb.root.join("win.txt"), "satu\r\ndua\r\ntiga\r\n").unwrap();
    let out = run(&sb, "edit_file", json!({"path": "win.txt", "old": "dua", "new": "DUA\nDUA2"}));
    assert!(out.ok, "{}", out.content);
    let isi = std::fs::read_to_string(sb.root.join("win.txt")).unwrap();
    assert_eq!(isi, "satu\r\nDUA\r\nDUA2\r\ntiga\r\n");
}

#[test]
fn list_glob_grep_and_info() {
    let sb = Sandbox::new("search");
    run(&sb, "write_file", json!({"path": "src/a.ts", "content": "const pesan = 'halo';\nfunction sapa() {}\n"}));
    run(&sb, "write_file", json!({"path": "src/util/b.ts", "content": "export const pesan = 'dunia';\n"}));
    run(&sb, "write_file", json!({"path": "README.md", "content": "# Judul\n"}));
    std::fs::create_dir_all(sb.root.join("node_modules/x")).unwrap();
    std::fs::write(sb.root.join("node_modules/x/c.ts"), "const pesan='abaikan';").unwrap();

    let out = run(&sb, "list_dir", json!({"path": "."}));
    assert!(out.ok);
    // folder dulu, lalu file
    let dir_pos = out.content.find("[DIR]  src/").unwrap();
    let file_pos = out.content.find("README.md").unwrap();
    assert!(dir_pos < file_pos, "{}", out.content);

    let out = run(&sb, "glob", json!({"pattern": "**/*.ts"}));
    assert!(out.ok, "{}", out.content);
    assert!(out.content.contains("src/a.ts"));
    assert!(out.content.contains("src/util/b.ts"));
    assert!(!out.content.contains("node_modules"), "node_modules harus dilewati: {}", out.content);

    let out = run(&sb, "grep", json!({"pattern": "pesan\\s*=", "include": "*.ts"}));
    assert!(out.ok, "{}", out.content);
    assert!(out.content.contains("src/a.ts:"));
    assert!(out.content.contains("1:7: const pesan = 'halo';"), "{}", out.content);
    assert!(out.content.contains("src/util/b.ts:"));
    assert!(!out.content.contains("abaikan"));

    let out = run(&sb, "file_info", json!({"path": "src/a.ts"}));
    assert!(out.ok);
    assert!(out.content.contains("tipe: file"));

    // read_file pada folder â†’ error yang jelas
    let out = run(&sb, "read_file", json!({"path": "src"}));
    assert!(!out.ok);
    assert!(out.content.contains("folder"));
}

#[test]
fn path_guard_denies_critical_and_asks_outside_root() {
    let sb = Sandbox::new("guard");
    // Sistem kritis: ditolak tanpa bertanya
    let out = run(&sb, "read_file", json!({"path": r"C:\Windows\System32\drivers\etc\hosts"}));
    assert!(!out.ok);
    assert!(out.content.contains("error denied"), "{}", out.content);
    assert!(sb.approved.lock().unwrap().is_empty());

    // Di luar root: tulis minta izin; jawaban false â†’ ditolak, jawaban true â†’ dijalankan.
    let outside = std::env::temp_dir().join(format!("homegpt-outside-{}.txt", uuid::Uuid::new_v4()));
    std::fs::write(&outside, "isi luar").unwrap();
    *sb.approve_answer.lock().unwrap() = false;
    let target = outside.to_string_lossy().to_string();
    let out = run(&sb, "write_file", json!({"path": target, "content": "diubah"}));
    assert!(!out.ok);
    assert!(out.content.contains("tidak mengizinkan"), "{}", out.content);
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "isi luar");
    assert!(sb.approved.lock().unwrap().iter().any(|a| a.starts_with("Ubah|")));

    *sb.approve_answer.lock().unwrap() = true;
    let out = run(&sb, "write_file", json!({"path": target, "content": "diubah"}));
    assert!(out.ok, "{}", out.content);
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "diubah");

    // Tanpa approver (mis. latar), akses di luar root ditolak, bukan digantung.
    let mut ctx = sb.ctx();
    ctx.approver = None;
    let res = tauri::async_runtime::block_on(execute(&ctx, "write_file", &json!({"path": target, "content": "lagi"}), None));
    assert!(!res.ok);
    assert!(res.content.contains("tidak mengizinkan"), "{}", res.content);
    let _ = std::fs::remove_file(&outside);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn run_command_output_exit_code_and_cwd() {
    let sb = Sandbox::new("shell");
    let ctx = sb.ctx();
    let out = execute(&ctx, "run_command", &json!({"command": "Write-Output 'halo dari powershell'; 1..3 | ForEach-Object { $_ }"}), None).await;
    assert!(out.ok);
    assert!(out.content.contains("halo dari powershell"), "{}", out.content);
    assert!(out.content.contains("3"), "{}", out.content);
    assert!(out.content.contains("exit code: 0"), "{}", out.content);
    let data = out.data.unwrap();
    assert_eq!(data["exitCode"], 0);
    assert_eq!(data["shell"], "powershell");

    // Exit code non-nol tetap dikembalikan sebagai hasil (bukan error tool).
    let out = execute(&ctx, "run_command", &json!({"command": "cmd /c exit 3"}), None).await;
    assert!(out.ok);
    assert_eq!(out.data.unwrap()["exitCode"], 3);

    // cwd relatif di dalam root dipakai (file dibuat di sana).
    let out = execute(&ctx, "run_command", &json!({"command": "New-Item -ItemType Directory -Force sub | Out-Null; Set-Content sub/hasil.txt 'ok'; Get-Location", "cwd": "."}), None).await;
    assert!(out.ok, "{}", out.content);
    assert!(sb.root.join("sub").join("hasil.txt").exists(), "{}", out.content);

    // Perintah yang menyebut path sistem kritis ditolak.
    let out = execute(&ctx, "run_command", &json!({"command": r"Get-Content C:\Windows\System32\drivers\etc\hosts"}), None).await;
    assert!(!out.ok);
    assert!(out.content.contains("dit\u{1eb1}lak") || out.content.contains("ditolak"), "{}", out.content);
    assert!(out.content.contains("error denied"), "{}", out.content);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn run_command_timeout_kills_process() {
    let sb = Sandbox::new("timeout");
    let ctx = sb.ctx();
    let t0 = std::time::Instant::now();
    let out = execute(&ctx, "run_command", &json!({"command": "Start-Sleep -Seconds 30; Write-Output 'tidak akan tercetak'", "timeout_s": 1}), None).await;
    assert!(out.ok);
    assert!(out.content.contains("TIMEOUT"), "{}", out.content);
    assert!(!out.content.contains("tidak akan tercetak"));
    assert!(t0.elapsed().as_secs() < 10, "harus berhenti dekat timeout, bukan 30 detik");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn background_process_start_poll_kill() {
    let sb = Sandbox::new("bg");
    let ctx = sb.ctx();
    let out = execute(&ctx, "start_process", &json!({"command": "Write-Output 'server siap'; Start-Sleep -Seconds 20"}), None).await;
    assert!(out.ok, "{}", out.content);
    let pid = out.data.as_ref().unwrap()["processId"].as_str().unwrap().to_string();
    assert!(out.content.contains("server siap"), "{}", out.content);

    let out = execute(&ctx, "poll_process", &json!({"process_id": pid, "wait_ms": 300}), None).await;
    assert!(out.ok, "{}", out.content);
    assert!(out.content.contains("masih berjalan"), "{}", out.content);

    let out = execute(&ctx, "kill_process", &json!({"process_id": pid}), None).await;
    assert!(out.ok, "{}", out.content);
    assert!(out.content.contains("dihentikan"), "{}", out.content);

    let out = execute(&ctx, "poll_process", &json!({"process_id": pid, "wait_ms": 500}), None).await;
    assert!(out.content.contains("selesai"), "{}", out.content);
}

#[test]
fn delete_moves_to_recycle_bin_and_protects_root() {
    let sb = Sandbox::new("delete");
    run(&sb, "write_file", json!({"path": "hapus.txt", "content": "x"}));
    let out = run(&sb, "delete_path", json!({"path": "hapus.txt"}));
    assert!(out.ok, "{}", out.content);
    assert!(out.content.contains("Recycle Bin"));
    assert!(!sb.root.join("hapus.txt").exists());

    // root sendiri tidak boleh dihapus lewat tool
    let out = run(&sb, "delete_path", json!({"path": "."}));
    assert!(!out.ok);
    assert!(out.content.contains("error denied"), "{}", out.content);
    assert!(sb.root.exists());
}

#[test]
fn move_path_and_create_dir() {
    let sb = Sandbox::new("move");
    run(&sb, "write_file", json!({"path": "a.txt", "content": "data"}));
    let out = run(&sb, "create_dir", json!({"path": "arsip/lama"}));
    assert!(out.ok);
    assert!(sb.root.join("arsip").join("lama").is_dir());
    let out = run(&sb, "move_path", json!({"from": "a.txt", "to": "arsip/lama/b.txt"}));
    assert!(out.ok, "{}", out.content);
    assert!(sb.root.join("arsip").join("lama").join("b.txt").exists());
    assert!(!sb.root.join("a.txt").exists());
}

