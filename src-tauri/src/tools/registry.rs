//! Registry tool: definisi JSON Schema (satu sumber untuk prompt) + dispatch eksekusi.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{json, Value};

use crate::tools::policy::Policy;
use crate::tools::shell::ProcessRegistry;

/// Error tool yang dikirim balik ke model sebagai hasil tool (bukan crash).
#[derive(Debug, Clone)]
pub struct ToolError {
    pub code: String,
    pub message: String,
}

impl ToolError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into() }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ToolOutcome {
    pub ok: bool,
    /// Teks yang dikirim ke model sebagai hasil tool.
    pub content: String,
    /// Ringkasan pendek untuk kartu di UI.
    pub preview: String,
    /// Data terstruktur untuk UI (diff, exit code, dll).
    pub data: Option<Value>,
    pub cancelled: bool,
}

/// Permintaan izin di luar root. Implementasi memancarkan event ke UI lalu MENUNGGU jawaban.
pub type Approver = Arc<dyn Fn(String, String) -> Result<bool, String> + Send + Sync>;

#[allow(dead_code)]
pub struct ToolHost {
    pub policy: Policy,
    pub processes: Arc<ProcessRegistry>,
    pub http: reqwest::Client,
}

#[derive(Clone)]
pub struct ToolCtx<'a> {
    pub cwd: PathBuf,
    pub session_id: &'a str,
    pub policy: &'a Policy,
    pub processes: &'a ProcessRegistry,
    pub http: &'a reqwest::Client,
    pub db: Option<&'a crate::db::Db>,
    pub confirm_dangerous: bool,
    pub approver: Option<Approver>,
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
}

impl<'a> ToolCtx<'a> {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub async fn request_approval(&self, action: &str, target: &str) -> bool {
        let Some(approver) = self.approver.clone() else {
            return false;
        };
        let action = action.to_string();
        let target = target.to_string();
        match tauri::async_runtime::spawn_blocking(move || approver(action, target)).await {
            Ok(Ok(v)) => v,
            _ => false,
        }
    }
}

/// Daftar definisi tool (JSON Schema). Urutan dipakai di prompt & UI.
pub fn specs() -> Vec<Value> {
    vec![
        json!({
            "name": "read_file",
            "description": "Baca isi file teks. Baris diberi nomor. Pakai offset (nomor baris awal, 1-based) dan limit untuk bagian tertentu file panjang.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Path file, relatif terhadap folder kerja atau absolut."},
                    "offset": {"type": "integer", "description": "Nomor baris awal (1-based). Default 1."},
                    "limit": {"type": "integer", "description": "Jumlah baris yang ditampilkan. Default 2000."}
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "write_file",
            "description": "Tulis file teks, membuat folder induk bila perlu. Menimpa file yang sudah ada. Untuk mengubah sebagian kecil file yang sudah ada, pakai edit_file.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Path file."},
                    "content": {"type": "string", "description": "Isi file lengkap."},
                    "createDirs": {"type": "boolean", "description": "Buat folder induk bila belum ada. Default true."}
                },
                "required": ["path", "content"]
            }
        }),
        json!({
            "name": "edit_file",
            "description": "Ganti teks tertentu di dalam file. 'old' harus cocok persis dengan isi file dan unik (atau set replaceAll=true). Mengembalikan ringkasan perubahan.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Path file."},
                    "old": {"type": "string", "description": "Teks lama yang akan diganti, persis seperti di file."},
                    "new": {"type": "string", "description": "Teks pengganti."},
                    "replaceAll": {"type": "boolean", "description": "Ganti semua kemunculan. Default false."}
                },
                "required": ["path", "old", "new"]
            }
        }),
        json!({
            "name": "list_dir",
            "description": "Tampilkan isi folder (folder ditandai [DIR]).",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Folder. Default folder kerja."},
                    "includeHidden": {"type": "boolean", "description": "Tampilkan entri berawalan titik. Default false."}
                }
            }
        }),
        json!({
            "name": "glob",
            "description": "Cari file berdasarkan pola glob relatif terhadap folder, mis. '**/*.ts' atau 'src/**/*.rs'.",
            "parameters": {
                "type": "object",
                "properties": {
                    "pattern": {"type": "string", "description": "Pola glob, mis. '**/*.md'."},
                    "path": {"type": "string", "description": "Folder awal. Default folder kerja."}
                },
                "required": ["pattern"]
            }
        }),
        json!({
            "name": "grep",
            "description": "Cari regex di dalam file teks dalam sebuah folder. Hasil dikelompokkan per file dengan nomor baris dan kolom.",
            "parameters": {
                "type": "object",
                "properties": {
                    "pattern": {"type": "string", "description": "Regex (gaya Rust/PCRE sederhana)."},
                    "path": {"type": "string", "description": "Folder awal. Default folder kerja."},
                    "include": {"type": "string", "description": "Filter glob nama file, mis. '*.ts'."}
                },
                "required": ["pattern"]
            }
        }),
        json!({
            "name": "create_dir",
            "description": "Buat folder (termasuk induknya).",
            "parameters": {
                "type": "object",
                "properties": {"path": {"type": "string", "description": "Path folder."}},
                "required": ["path"]
            }
        }),
        json!({
            "name": "move_path",
            "description": "Pindahkan atau ganti nama file/folder.",
            "parameters": {
                "type": "object",
                "properties": {
                    "from": {"type": "string", "description": "Path sumber."},
                    "to": {"type": "string", "description": "Path tujuan."},
                    "overwrite": {"type": "boolean", "description": "Timpa bila tujuan sudah ada. Default false."}
                },
                "required": ["from", "to"]
            }
        }),
        json!({
            "name": "delete_path",
            "description": "Pindahkan file atau folder ke Recycle Bin (bisa dipulihkan). Folder kerja sendiri tidak bisa dihapus.",
            "parameters": {
                "type": "object",
                "properties": {"path": {"type": "string", "description": "Path yang akan dihapus."}},
                "required": ["path"]
            }
        }),
        json!({
            "name": "file_info",
            "description": "Info file atau folder: tipe, ukuran, waktu diubah.",
            "parameters": {
                "type": "object",
                "properties": {"path": {"type": "string", "description": "Path."}},
                "required": ["path"]
            }
        }),
        json!({
            "name": "run_command",
            "description": "Jalankan perintah terminal lalu tunggu sampai selesai. Default PowerShell di folder kerja. Output dibatasi 40 KB, timeout default 120 detik (maks 900). Jangan pakai untuk server yang berjalan lama; pakai start_process.",
            "parameters": {
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "Perintah yang dijalankan."},
                    "shell": {"type": "string", "enum": ["powershell", "cmd"], "description": "Default powershell."},
                    "cwd": {"type": "string", "description": "Folder kerja perintah. Default folder kerja."},
                    "timeout_s": {"type": "integer", "description": "Batas waktu dalam detik (1-900)."}
                },
                "required": ["command"]
            }
        }),
        json!({
            "name": "start_process",
            "description": "Mulai perintah yang berjalan di latar (mis. dev server) dan kembalikan process_id untuk dipantau lewat poll_process dan dihentikan lewat kill_process.",
            "parameters": {
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "Perintah yang dijalankan."},
                    "shell": {"type": "string", "enum": ["powershell", "cmd"], "description": "Default powershell."},
                    "cwd": {"type": "string", "description": "Folder kerja perintah."}
                },
                "required": ["command"]
            }
        }),
        json!({
            "name": "poll_process",
            "description": "Ambil status dan output terbaru dari proses latar. Opsional tunggu sampai wait_ms sebelum menjawab.",
            "parameters": {
                "type": "object",
                "properties": {
                    "process_id": {"type": "string", "description": "ID dari start_process."},
                    "wait_ms": {"type": "integer", "description": "Tunggu hingga milidetik ini (maks 30000)."}
                },
                "required": ["process_id"]
            }
        }),
        json!({
            "name": "kill_process",
            "description": "Hentikan proses latar beserta seluruh proses anaknya.",
            "parameters": {
                "type": "object",
                "properties": {"process_id": {"type": "string", "description": "ID dari start_process."}},
                "required": ["process_id"]
            }
        }),
        json!({
            "name": "fetch_url",
            "description": "Ambil isi halaman web (http/https) dan kembalikan teksnya tanpa tag HTML.",
            "parameters": {
                "type": "object",
                "properties": {
                    "url": {"type": "string", "description": "URL lengkap dengan https://."},
                    "format": {"type": "string", "enum": ["text", "html"], "description": "Default text."}
                },
                "required": ["url"]
            }
        }),
        json!({
            "name": "set_todos",
            "description": "Tetapkan daftar tugas (checklist) untuk tugas yang butuh banyak langkah. Panggil ulang setiap kali status berubah. Tampil di panel tugas pada UI.",
            "parameters": {
                "type": "object",
                "properties": {
                    "todos": {
                        "type": "array",
                        "description": "Daftar tugas berurutan.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "text": {"type": "string", "description": "Deskripsi singkat tugas."},
                                "status": {"type": "string", "enum": ["pending", "in_progress", "done", "cancelled"], "description": "Status tugas saat ini."}
                            },
                            "required": ["text", "status"]
                        }
                    }
                },
                "required": ["todos"]
            }
        }),
        json!({
            "name": "save_memory",
            "description": "Simpan satu fakta/preferensi/koreksi/proyek tentang pengguna ke memori jangka panjang agar diingat di sesi lain. Simpan hanya hal stabil dan berguna lintas sesi; satu panggilan = satu hal singkat. Jangan menyimpan rahasia (kata sandi, API key) atau hal yang sudah ada.",
            "parameters": {
                "type": "object",
                "properties": {
                    "kind": {"type": "string", "enum": ["fact", "preference", "correction", "project"], "description": "fact = fakta stabil tentang pengguna; preference = selera/gaya yang disukai; correction = koreksi atas kesalahanmu yang perlu diingat; project = konteks proyek yang sedang dikerjakan."},
                    "content": {"type": "string", "description": "Satu pernyataan singkat, jelas, dan mandiri (maksimal 600 karakter)."},
                    "pinned": {"type": "boolean", "description": "Penting, selalu diingat. Default false."}
                },
                "required": ["kind", "content"]
            }
        }),
        json!({
            "name": "forget_memory",
            "description": "Hapus memori jangka panjang yang salah, sudah usang, atau diminta pengguna untuk dilupakan. Bisa pakai 'id' (dari memory_search) atau 'content' (potongan isi memori; semua yang mengandung potongan itu dihapus).",
            "parameters": {
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "ID memori (dari memory_search)."},
                    "content": {"type": "string", "description": "Potongan teks memori yang ingin dihapus."}
                }
            }
        }),
        json!({
            "name": "memory_search",
            "description": "Cari memori jangka panjang yang tersimpan (di luar yang sudah ada di prompt) berdasarkan kata kunci.",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Kata kunci pencarian."}
                },
                "required": ["query"]
            }
        }),
        json!({
            "name": "read_profile",
            "description": "Baca dokumen profil pengguna saat ini (cara pengguna bekerja, preferensi jawaban, hal yang tidak disukai).",
            "parameters": {"type": "object", "properties": {}}
        }),
        json!({
            "name": "update_profile",
            "description": "Ganti seluruh dokumen profil pengguna (ringkas, markdown, maksimal 4000 karakter) berdasarkan pola berulang yang benar-benar terlihat: gaya jawaban yang disukai, bahasa, panjang, format, kebiasaan kerja, hal yang selalu dikoreksi. SELALU baca profil dulu (read_profile) sebelum memperbarui; kirim ulang isi lengkap yang baru. Jangan menambah kesimpulan dari satu kejadian.",
            "parameters": {
                "type": "object",
                "properties": {
                    "body": {"type": "string", "description": "Isi lengkap profil yang baru (markdown)."},
                    "reason": {"type": "string", "description": "Ringkasan singkat apa yang diubah dan buktinya, mis. 'Dari 5 feedback: pengguna selalu minta jawaban lebih ringkas'."}
                },
                "required": ["body", "reason"]
            }
        }),
    ]
}

/// Daftar nama tool (untuk prompt & validasi cepat).
#[allow(dead_code)]
pub fn names() -> Vec<String> {
    specs()
        .iter()
        .filter_map(|s| s.get("name").and_then(|v| v.as_str()).map(|s| s.to_string()))
        .collect()
}

#[allow(dead_code)]
const ALL_NAMES: &[&str] = &[
    "read_file", "write_file", "edit_file", "list_dir", "glob", "grep", "create_dir", "move_path",
    "delete_path", "file_info", "run_command", "start_process", "poll_process", "kill_process",
    "fetch_url", "set_todos", "save_memory", "forget_memory", "memory_search", "read_profile", "update_profile",
];

/// Tool yang mengubah state (filesystem/eksekusi/memori) → dijalankan berurutan dan tercatat.
#[allow(dead_code)]
pub fn is_mutating(name: &str) -> bool {
    matches!(
        name,
        "write_file"
            | "edit_file"
            | "create_dir"
            | "move_path"
            | "delete_path"
            | "run_command"
            | "start_process"
            | "kill_process"
            | "set_todos"
            | "save_memory"
            | "forget_memory"
            | "update_profile"
    )
}

pub fn is_read_only(name: &str) -> bool {
    matches!(name, "read_file" | "list_dir" | "glob" | "grep" | "file_info" | "fetch_url" | "poll_process")
}

/// Jalankan satu tool dan kembalikan `ToolOutcome` (error apa pun sudah dikemas).
/// `ui_event` dipanggil untuk tool yang memberi update real-time ke UI (todos).
pub async fn execute(
    ctx: &ToolCtx<'_>,
    name: &str,
    args: &Value,
    on_todos: Option<&(dyn Fn(&Value) + Send + Sync)>,
) -> ToolOutcome {
    if ctx.cancelled() {
        return ToolOutcome {
            ok: false,
            content: "Dihentikan oleh pengguna sebelum tool dijalankan.".into(),
            preview: format!("{name}: dihentikan"),
            data: None,
            cancelled: true,
        };
    }
    let result: Result<ToolOutcome, ToolError> = match name {
        "read_file" => crate::tools::fs::read_file(ctx, args).await,
        "write_file" => crate::tools::fs::write_file(ctx, args).await,
        "edit_file" => crate::tools::fs::edit_file(ctx, args).await,
        "list_dir" => crate::tools::fs::list_dir(ctx, args).await,
        "glob" => crate::tools::fs::glob(ctx, args).await,
        "grep" => crate::tools::fs::grep(ctx, args).await,
        "create_dir" => crate::tools::fs::create_dir(ctx, args).await,
        "move_path" => crate::tools::fs::move_path(ctx, args).await,
        "delete_path" => crate::tools::fs::delete_path(ctx, args).await,
        "file_info" => crate::tools::fs::file_info(ctx, args).await,
        "run_command" => crate::tools::shell::run_command(ctx, args).await,
        "start_process" => crate::tools::shell::start_process(ctx, args).await,
        "poll_process" => crate::tools::shell::poll_process(ctx, args).await,
        "kill_process" => crate::tools::shell::kill_process(ctx, args).await,
        "fetch_url" => crate::tools::web::fetch_url(ctx, args).await,
        "set_todos" => crate::tools::todos::set_todos(ctx, args, on_todos).await,
        "save_memory" => crate::tools::memory_tools::save_memory(ctx, args).await,
        "forget_memory" => crate::tools::memory_tools::forget_memory(ctx, args).await,
        "memory_search" => crate::tools::memory_tools::memory_search(ctx, args).await,
        "read_profile" => crate::tools::memory_tools::read_profile(ctx, args).await,
        "update_profile" => crate::tools::memory_tools::update_profile(ctx, args).await,
        other => Err(ToolError::new("unknown_tool", format!("Tool '{other}' tidak dikenal."))),
    };
    match result {
        Ok(o) => o,
        Err(e) => ToolOutcome {
            ok: false,
            content: format!("[error {}] {}", e.code, e.message),
            preview: format!("{name}: {}", e.message.chars().take(80).collect::<String>()),
            data: Some(json!({"kind": "error", "code": e.code})),
            cancelled: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_are_wellformed_and_named() {
        let s = specs();
        assert_eq!(s.len(), ALL_NAMES.len());
        for (spec, expected) in s.iter().zip(ALL_NAMES) {
            assert_eq!(spec["name"].as_str().unwrap(), *expected);
            assert_eq!(spec["parameters"]["type"], "object");
            assert!(spec["description"].as_str().unwrap().len() > 20);
            assert_eq!(spec["parameters"]["properties"].is_object(), true);
        }
        assert_eq!(names().len(), ALL_NAMES.len());
    }

    #[test]
    fn mutating_classification() {
        assert!(is_mutating("run_command"));
        assert!(is_mutating("delete_path"));
        assert!(!is_mutating("read_file"));
        assert!(is_read_only("grep"));
        assert!(!is_read_only("write_file"));
    }
}

