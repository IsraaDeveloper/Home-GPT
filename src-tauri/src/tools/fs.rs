//! Tool filesystem. Semua path masuk lewat `resolve_path` → dicek `Policy` → dieksekusi.
//! Mencegah akses ke sistem kritis & escape lewat symlink/junction.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

use globset::{Glob, GlobSetBuilder};
use regex::Regex;
use serde_json::{json, Value};
use walkdir::WalkDir;

use crate::tools::policy::{resolve_path, Access, Decision};
use crate::tools::{ToolCtx, ToolError, ToolOutcome};

/// Batas ukuran file yang dibaca tool supaya konteks tidak jebol.
const MAX_READ_BYTES: usize = 256 * 1024;
const MAX_READ_LINES: usize = 2000;
const MAX_LIST_ENTRIES: usize = 500;
const MAX_GREP_MATCHES: usize = 200;
const MAX_OFFSET_BYTES: u64 = 2 * 1024 * 1024; // file lebih besar dari 2 MB tidak bisa di-offset scan

fn bad_args(msg: &str) -> ToolError {
    ToolError::new("validation", msg.to_string())
}

fn access_for(access: Access) -> &'static str {
    match access {
        Access::Read => "Baca",
        Access::Write => "Ubah",
        Access::Exec => "Jalankan",
    }
}

/// Periksa path sebelum eksekusi. Mengembalikan path absolut atau error yang siap dikirim ke AI/pengguna.
async fn check_path(ctx: &ToolCtx<'_>, raw: &str, access: Access) -> Result<PathBuf, ToolError> {
    let resolved = resolve_path(&ctx.cwd, raw).map_err(|e| ToolError::new("validation", e))?;
    match ctx.policy.check(&resolved, access) {
        Decision::Allow => Ok(resolved),
        Decision::Deny => Err(ToolError::new(
            "denied",
            format!(
                "Akses ditolak: {} berada di lokasi sistem yang dilindungi.",
                resolved.display()
            ),
        )),
        Decision::Ask => {
            let approved = ctx
                .request_approval(access_for(access), &resolved.to_string_lossy())
                .await;
            if approved {
                Ok(resolved)
            } else {
                Err(ToolError::new(
                    "denied",
                    format!(
                        "Pengguna tidak mengizinkan akses {} ke {}.",
                        access_for(access).to_lowercase(),
                        resolved.display()
                    ),
                ))
            }
        }
    }
}

fn ok_output(content: impl Into<String>, preview: impl Into<String>) -> ToolOutcome {
    ToolOutcome {
        ok: true,
        content: content.into(),
        preview: preview.into(),
        data: None,
        cancelled: false,
    }
}

fn is_text_bytes(bytes: &[u8]) -> bool {
    // Anggap biner bila ada byte NUL dalam 8KB pertama.
    !bytes[..bytes.len().min(8192)].contains(&0)
}

/* --------------------------------- read_file -------------------------------- */

pub async fn read_file(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
    // offset = nomor baris awal (1-based), limit = jumlah baris yang ditampilkan.
    let start_line = args.get("offset").and_then(|v| v.as_u64()).map(|v| v.max(1) as usize).unwrap_or(1);
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .unwrap_or(MAX_READ_LINES)
        .clamp(1, MAX_READ_LINES);

    let abs = check_path(ctx, path, Access::Read).await?;
    let meta = fs::metadata(&abs).map_err(|e| ToolError::new("not_found", format!("File tidak bisa dibaca: {e}")))?;
    if meta.is_dir() {
        return Err(ToolError::new("validation", "Path adalah folder. Pakai list_dir."));
    }
    let file_len = meta.len();
    let mut file = fs::File::open(&abs).map_err(|e| ToolError::new("io", format!("Gagal membuka file: {e}")))?;

    // Baca paling banyak MAX_READ_BYTES + 4KB (cukup untuk mendeteksi pemotongan).
    let mut buf = Vec::with_capacity(file_len.min((MAX_READ_BYTES + 4096) as u64) as usize);
    Read::by_ref(&mut file)
        .take((MAX_READ_BYTES + 4096) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| ToolError::new("io", format!("Gagal membaca file: {e}")))?;

    let truncated_bytes = buf.len() > MAX_READ_BYTES || (file_len as usize) > buf.len();
    if truncated_bytes {
        // Potong di batas UTF-8 yang valid.
        buf.truncate(MAX_READ_BYTES);
        while !buf.is_empty() && std::str::from_utf8(&buf).is_err() {
            buf.pop();
        }
    }
    if !is_text_bytes(&buf) {
        return Err(ToolError::new(
            "validation",
            "File ini biner, bukan teks. Tool read_file hanya untuk file teks.",
        ));
    }
    let content = String::from_utf8_lossy(&buf).into_owned();
    let lines: Vec<&str> = content.lines().collect();
    if start_line > 1 && truncated_bytes {
        // Bagian setelah MAX_READ_BYTES tidak ada di buffer; baca langsung dari disk (file besar).
        let mut rest = String::new();
        file.seek(SeekFrom::Start(0)).map_err(|e| ToolError::new("io", format!("Gagal membaca file: {e}")))?;
        file.take(MAX_OFFSET_BYTES)
            .read_to_string(&mut rest)
            .map_err(|_| ToolError::new("validation", "File ini terlalu besar untuk dibaca dengan offset (maks 2 MB)."))?;
        let rest_lines: Vec<&str> = rest.lines().collect();
        let total = rest_lines.len();
        return render_lines(&rest_lines, start_line, limit, &abs, total, true);
    }
    render_lines(&lines, start_line, limit, &abs, lines.len(), truncated_bytes)
}

fn render_lines(
    lines: &[&str],
    start_line: usize,
    limit: usize,
    abs: &std::path::Path,
    total_lines: usize,
    truncated: bool,
) -> Result<ToolOutcome, ToolError> {
    let from = start_line.saturating_sub(1).min(lines.len());
    let to = (from + limit).min(lines.len());
    let shown: Vec<String> = lines[from..to]
        .iter()
        .enumerate()
        .map(|(i, l)| format!("{:>5}  {}", from + i + 1, l))
        .collect();
    let mut out = shown.join("\n");
    let more = to < total_lines;
    if truncated || more {
        out.push_str(&format!(
            "\n\n[terpotong: menampilkan baris {}-{} dari {} baris. Pakai offset={} untuk lanjut.]",
            from + 1,
            to.max(from + 1),
            total_lines,
            to + 1
        ));
    }
    let preview = if more || truncated {
        format!("Baca {} (baris {}-{}, terpotong)", abs.display(), from + 1, to.max(from + 1))
    } else {
        format!("Baca {} ({} baris)", abs.display(), shown.len())
    };
    Ok(ok_output(out, preview))
}

/* --------------------------------- write_file -------------------------------- */

pub async fn write_file(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
    let content = args.get("content").and_then(|v| v.as_str()).ok_or_else(|| bad_args("Field 'content' wajib diisi."))?;
    let create_dirs = args.get("createDirs").and_then(|v| v.as_bool()).unwrap_or(true);

    if content.len() > 8 * 1024 * 1024 {
        return Err(ToolError::new("validation", "Isi file terlalu besar (maksimal 8 MB)."));
    }
    let abs = check_path(ctx, path, Access::Write).await?;
    if let Some(parent) = abs.parent() {
        if create_dirs {
            fs::create_dir_all(parent).map_err(|e| ToolError::new("io", format!("Gagal membuat folder: {e}")))?;
        } else if !parent.exists() {
            return Err(ToolError::new("not_found", "Folder induk belum ada."));
        }
    }
    let existed = abs.exists();
    let old_len = if existed { fs::metadata(&abs).map(|m| m.len()).unwrap_or(0) } else { 0 };
    fs::write(&abs, content.as_bytes()).map_err(|e| ToolError::new("io", format!("Gagal menulis file: {e}")))?;
    let lines = content.lines().count();
    Ok(ok_output(
        format!(
            "{}: {}\n{} baris, {} byte{}",
            if existed { "File ditulis ulang" } else { "File dibuat" },
            abs.display(),
            lines,
            content.len(),
            if existed { format!(" (sebelumnya {old_len} byte)") } else { String::new() }
        ),
        format!("{} {}", if existed { "Tulis ulang" } else { "Buat" }, abs.display()),
    ))
}

/* --------------------------------- edit_file --------------------------------- */

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    /// " " | "+" | "-"
    pub kind: String,
    pub text: String,
}

/// Diff baris sederhana berbasis LCS (cukup untuk file sampai beberapa ribu baris).
pub fn line_diff(old: &str, new: &str) -> Vec<DiffLine> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let mut out = Vec::new();
    if a.len() * b.len() > 4_000_000 {
        // Terlalu besar untuk LCS: tampilkan ringkasan blok.
        for l in &a {
            out.push(DiffLine { kind: "-".into(), text: l.to_string() });
        }
        for l in &b {
            out.push(DiffLine { kind: "+".into(), text: l.to_string() });
        }
        return out;
    }
    let n = a.len();
    let m = b.len();
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] { dp[i + 1][j + 1] + 1 } else { dp[i + 1][j].max(dp[i][j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(DiffLine { kind: " ".into(), text: a[i].to_string() });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(DiffLine { kind: "-".into(), text: a[i].to_string() });
            i += 1;
        } else {
            out.push(DiffLine { kind: "+".into(), text: b[j].to_string() });
            j += 1;
        }
    }
    while i < n {
        out.push(DiffLine { kind: "-".into(), text: a[i].to_string() });
        i += 1;
    }
    while j < m {
        out.push(DiffLine { kind: "+".into(), text: b[j].to_string() });
        j += 1;
    }
    out
}

pub async fn edit_file(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
    let old = args.get("old").and_then(|v| v.as_str()).ok_or_else(|| bad_args("Field 'old' wajib diisi."))?;
    let new = args.get("new").and_then(|v| v.as_str()).ok_or_else(|| bad_args("Field 'new' wajib diisi."))?;
    let replace_all = args.get("replaceAll").and_then(|v| v.as_bool()).unwrap_or(false);

    if old.is_empty() {
        return Err(bad_args("Teks 'old' tidak boleh kosong. Pakai write_file untuk membuat file baru."));
    }
    if old == new {
        return Err(bad_args("Teks 'old' dan 'new' identik, tidak ada yang diubah."));
    }
    let abs = check_path(ctx, path, Access::Write).await?;
    let original = fs::read_to_string(&abs).map_err(|e| ToolError::new("not_found", format!("File tidak bisa dibaca: {e}")))?;

    // Normalisasi akhir baris: file Windows CRLF, input dari model LF.
    let crlf = original.contains("\r\n");
    let normalized = original.replace("\r\n", "\n");
    let count = normalized.matches(old).count();
    if count == 0 {
        // Coba cocokkan dengan kelonggaran spasi di ujung baris (model kadang menambah/menghapus spasi trailing).
        let alt = find_loose(&normalized, old);
        return Err(ToolError::new(
            "validation",
            match alt {
                Some(_) => "Teks 'old' tidak ditemukan persis, tetapi ada kemiripan (beda spasi/baris baru di ujung). Salin ulang teks lama persis seperti di read_file.".to_string(),
                None => "Teks 'old' tidak ditemukan di file. Baca ulang file dengan read_file untuk melihat isi terbaru.".to_string(),
            },
        ));
    }
    if count > 1 && !replace_all {
        return Err(ToolError::new(
            "validation",
            format!("Teks 'old' muncul {count} kali. Perjelas teks 'old' atau set replaceAll=true bila memang ingin mengganti semuanya."),
        ));
    }
    let replaced = if replace_all {
        normalized.replace(old, new)
    } else {
        normalized.replacen(old, new, 1)
    };
    let to_write = if crlf { replaced.replace('\n', "\r\n") } else { replaced.clone() };
    fs::write(&abs, to_write.as_bytes()).map_err(|e| ToolError::new("io", format!("Gagal menulis file: {e}")))?;

    let diff = line_diff(&normalized, &replaced);
    let added = diff.iter().filter(|d| d.kind == "+").count();
    let removed = diff.iter().filter(|d| d.kind == "-").count();
    let preview_lines: Vec<&str> = diff
        .iter()
        .filter(|d| d.kind != " ")
        .take(12)
        .map(|d| if d.kind == "+" { "plus" } else { "minus" })
        .collect();
    let _ = preview_lines;

    // Konten untuk model: ringkasan + potongan diff (maks 60 baris perubahan).
    let mut content = format!(
        "Mengganti {} bagian di {} (+{} -{}).\n",
        if replace_all { count } else { 1 },
        abs.display(),
        added,
        removed
    );
    let mut shown = 0;
    for d in diff.iter().filter(|d| d.kind != " ") {
        if shown >= 60 {
            content.push_str("... (diff dipotong)\n");
            break;
        }
        content.push_str(&d.kind);
        content.push_str(&d.text);
        content.push('\n');
        shown += 1;
    }
    let mut outcome = ok_output(content, format!("Edit {} (+{} -{})", abs.display(), added, removed));
    outcome.data = Some(json!({ "diff": diff, "added": added, "removed": removed }));
    Ok(outcome)
}

/// Cari apakah `needle` muncul bila spasi trailing tiap baris diabaikan (untuk pesan error yang lebih informatif).
fn find_loose(haystack: &str, needle: &str) -> Option<usize> {
    let trimmed_needle: Vec<&str> = needle.lines().map(|l| l.trim_end()).collect();
    if trimmed_needle.is_empty() {
        return None;
    }
    let lines: Vec<&str> = haystack.lines().collect();
    let n = trimmed_needle.len();
    if lines.len() < n {
        return None;
    }
    for i in 0..=(lines.len() - n) {
        if (0..n).all(|k| lines[i + k].trim_end() == trimmed_needle[k]) {
            return Some(i);
        }
    }
    None
}

/* --------------------------------- list_dir ---------------------------------- */

pub async fn list_dir(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
    let include_hidden = args.get("includeHidden").and_then(|v| v.as_bool()).unwrap_or(false);
    let abs = check_path(ctx, raw, Access::Read).await?;
    let rd = fs::read_dir(&abs).map_err(|e| ToolError::new("not_found", format!("Folder tidak bisa dibaca: {e}")))?;

    let mut entries: Vec<(bool, u64, String)> = Vec::new();
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if !include_hidden && name.starts_with('.') {
            continue;
        }
        let meta = ent.metadata().ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        entries.push((is_dir, len, name));
    }
    entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.to_lowercase().cmp(&b.2.to_lowercase())));
    let total = entries.len();
    let shown = &entries[..entries.len().min(MAX_LIST_ENTRIES)];

    let mut out = format!("{}\n", abs.display());
    for (is_dir, len, name) in shown {
        if *is_dir {
            out.push_str(&format!("  [DIR]  {name}/\n"));
        } else {
            out.push_str(&format!("  {:<8} {name}\n", human_size(*len)));
        }
    }
    if total > shown.len() {
        out.push_str(&format!("\n... dan {} entri lainnya\n", total - shown.len()));
    }
    if total == 0 {
        out.push_str("  (folder kosong)\n");
    }
    Ok(ok_output(out, format!("{} item di {}", total, abs.display())))
}

fn human_size(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    }
}

/* ----------------------------------- glob ----------------------------------- */

fn build_globset(patterns: &[String]) -> Result<globset::GlobSet, ToolError> {
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        let g = Glob::new(p).map_err(|e| ToolError::new("validation", format!("Pola glob tidak valid: {e}")))?;
        b.add(g);
    }
    b.build().map_err(|e| ToolError::new("validation", format!("Pola glob tidak valid: {e}")))
}

pub async fn glob(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let root_raw = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
    let pattern = args.get("pattern").and_then(|v| v.as_str()).unwrap_or("*");
    let abs = check_path(ctx, root_raw, Access::Read).await?;
    let set = build_globset(&[pattern.to_string()])?;

    let base = abs.clone();
    let set2 = set.clone();
    let cwd = ctx.cwd.clone();
    // Walk bisa lama di folder besar: jalankan di thread blocking dengan batas.
    let hits = tauri::async_runtime::spawn_blocking(move || {
        let mut out: Vec<String> = Vec::new();
        for entry in WalkDir::new(&base)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                let name = e.file_name().to_string_lossy();
                !(e.file_type().is_dir() && matches!(name.as_ref(), ".git" | "node_modules" | "target" | "__pycache__"))
            })
            .filter_map(|e| e.ok())
        {
            if out.len() >= 300 {
                break;
            }
            let rel = entry.path().strip_prefix(&base).unwrap_or(entry.path());
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if !rel_str.is_empty() && set2.is_match(&rel_str) {
                let display = entry.path().strip_prefix(&cwd).unwrap_or(entry.path());
                out.push(display.to_string_lossy().replace('\\', "/"));
            }
        }
        out
    })
    .await
    .map_err(|e| ToolError::new("internal", format!("Gagal menjalankan glob: {e}")))?;

    let content = if hits.is_empty() {
        format!("Tidak ada file yang cocok dengan pola '{pattern}' di {}", abs.display())
    } else {
        let mut s = hits.join("\n");
        if hits.len() >= 300 {
            s.push_str("\n... (maksimal 300 hasil)");
        }
        s
    };
    let preview = if hits.is_empty() { format!("Tidak ada hasil untuk {pattern}") } else { format!("{} file cocok", hits.len()) };
    Ok(ok_output(content, preview))
}

/* ----------------------------------- grep ----------------------------------- */

fn split_line_col(line: &str, m: regex::Match) -> (usize, usize) {
    let col = line[..m.start()].chars().count() + 1;
    (m.start(), col)
}

pub async fn grep(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let root_raw = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
    let pattern = args.get("pattern").and_then(|v| v.as_str()).unwrap_or("");
    let include = args.get("include").and_then(|v| v.as_str());
    let abs = check_path(ctx, root_raw, Access::Read).await?;
    if pattern.is_empty() {
        return Err(bad_args("Field 'pattern' wajib diisi."));
    }
    let re = Regex::new(pattern).map_err(|e| ToolError::new("validation", format!("Regex tidak valid: {e}")))?;
    let include_set = match include {
        Some(inc) if !inc.trim().is_empty() => Some(build_globset(&[inc.to_string()])?),
        _ => None,
    };

    let base = abs.clone();
    let cwd = ctx.cwd.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let mut lines_out: Vec<String> = Vec::new();
        let mut matched_files = 0usize;
        let mut total = 0usize;
        let mut truncated = false;
        'walk: for entry in WalkDir::new(&base)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                let name = e.file_name().to_string_lossy();
                !(e.file_type().is_dir() && matches!(name.as_ref(), ".git" | "node_modules" | "target" | "__pycache__" | "dist"))
            })
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let rel = entry.path().strip_prefix(&base).unwrap_or(entry.path());
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if let Some(set) = &include_set {
                if !set.is_match(&rel_str) {
                    continue;
                }
            }
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            if meta.len() > 2 * 1024 * 1024 {
                continue; // lewati file besar
            }
            let bytes = match fs::read(entry.path()) {
                Ok(b) => b,
                Err(_) => continue,
            };
            if !is_text_bytes(&bytes) {
                continue;
            }
            let text = String::from_utf8_lossy(&bytes);
            let display = entry.path().strip_prefix(&cwd).unwrap_or(entry.path()).to_string_lossy().replace('\\', "/");
            let mut file_had_match = false;
            for (i, line) in text.lines().enumerate() {
                if let Some(m) = re.find(line) {
                    if !file_had_match {
                        if matched_files > 0 {
                            lines_out.push(String::new());
                        }
                        lines_out.push(format!("{display}:"));
                        file_had_match = true;
                        matched_files += 1;
                    }
                    let (_, col) = split_line_col(line, m);
                    let shown = line.chars().take(240).collect::<String>();
                    lines_out.push(format!("  {}:{}: {}", i + 1, col, shown.trim_end()));
                    total += 1;
                    if total >= MAX_GREP_MATCHES {
                        truncated = true;
                        break 'walk;
                    }
                }
            }
        }
        (lines_out.join("\n"), matched_files, total, truncated)
    })
    .await
    .map_err(|e| ToolError::new("internal", format!("Gagal menjalankan grep: {e}")))?;

    let (mut content, files, total, truncated) = outcome;
    if total == 0 {
        content = format!("Tidak ada baris yang cocok dengan /{pattern}/ di {}", abs.display());
    } else if truncated {
        content.push_str(&format!("\n... (maksimal {MAX_GREP_MATCHES} kecocokan)"));
    }
    Ok(ok_output(content, format!("{total} kecocokan di {files} file")))
}

/* --------------------------- create_dir / move / delete -------------------------- */

pub async fn create_dir(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
    let abs = check_path(ctx, raw, Access::Write).await?;
    let existed = abs.exists();
    fs::create_dir_all(&abs).map_err(|e| ToolError::new("io", format!("Gagal membuat folder: {e}")))?;
    Ok(ok_output(
        format!("{}: {}", if existed { "Folder sudah ada" } else { "Folder dibuat" }, abs.display()),
        format!("{} {}", if existed { "Folder ada" } else { "Buat folder" }, abs.display()),
    ))
}

pub async fn move_path(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let from = args.get("from").and_then(|v| v.as_str()).unwrap_or("");
    let to = args.get("to").and_then(|v| v.as_str()).unwrap_or("");
    let from_abs = check_path(ctx, from, Access::Write).await?;
    let to_abs = check_path(ctx, to, Access::Write).await?;
    if !from_abs.exists() {
        return Err(ToolError::new("not_found", format!("Sumber tidak ada: {}", from_abs.display())));
    }
    if to_abs.exists() && args.get("overwrite").and_then(|v| v.as_bool()).unwrap_or(false) == false {
        return Err(ToolError::new(
            "validation",
            format!("Tujuan sudah ada: {}. Set overwrite=true untuk menimpanya.", to_abs.display()),
        ));
    }
    if let Some(parent) = to_abs.parent() {
        fs::create_dir_all(parent).map_err(|e| ToolError::new("io", format!("Gagal membuat folder tujuan: {e}")))?;
    }
    fs::rename(&from_abs, &to_abs).map_err(|e| ToolError::new("io", format!("Gagal memindahkan: {e}")))?;
    Ok(ok_output(
        format!("Dipindahkan: {} -> {}", from_abs.display(), to_abs.display()),
        format!("Pindah ke {}", to_abs.display()),
    ))
}

pub async fn delete_path(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
    let abs = check_path(ctx, raw, Access::Write).await?;

    // Lindungi: jangan hapus root kerja (atau folder induknya) lewat tool.
    let abs_norm = abs.to_string_lossy().to_lowercase();
    for root in ctx.policy.roots() {
        let root_norm = root.to_string_lossy().to_lowercase();
        if abs_norm == root_norm || root_norm.starts_with(&format!("{abs_norm}\\")) {
            return Err(ToolError::new("denied", "Folder kerja (atau folder induknya) tidak boleh dihapus lewat tool."));
        }
    }
    let meta = fs::symlink_metadata(&abs).map_err(|e| ToolError::new("not_found", format!("Path tidak ada: {e}")))?;
    let is_dir = meta.is_dir();
    let size = if is_dir { dir_size(&abs) } else { meta.len() };

    // Konfirmasi tambahan bila pengaturan confirm_dangerous aktif.
    if ctx.confirm_dangerous {
        let approved = ctx
            .request_approval("Hapus permanen", &format!("{} ({})", abs.display(), human_size(size)))
            .await;
        if !approved {
            return Err(ToolError::new("denied", "Pengguna tidak mengizinkan penghapusan."));
        }
    }

    // Ke Recycle Bin supaya bisa dipulihkan.
    trash::delete(&abs).map_err(|e| ToolError::new("io", format!("Gagal memindahkan ke Recycle Bin: {e}")))?;
    Ok(ok_output(
        format!(
            "{} dipindahkan ke Recycle Bin: {} ({})",
            if is_dir { "Folder" } else { "File" },
            abs.display(),
            human_size(size)
        ),
        format!("Hapus {} -> Recycle Bin", abs.display()),
    ))
}

fn dir_size(path: &std::path::Path) -> u64 {
    WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/* --------------------------------- file_info --------------------------------- */

pub async fn file_info(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
    let abs = check_path(ctx, raw, Access::Read).await?;
    let meta = fs::metadata(&abs).map_err(|e| ToolError::new("not_found", format!("Path tidak ada: {e}")))?;
    let modified = meta
        .modified()
        .ok()
        .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        .unwrap_or_default();
    let kind = if meta.is_dir() { "folder" } else { "file" };
    let size = if meta.is_dir() { dir_size(&abs) } else { meta.len() };
    let content = format!(
        "path: {}\ntipe: {}\nukuran: {}\ndiubah: {}\nreadonly: {}",
        abs.display(),
        kind,
        human_size(size),
        modified,
        meta.permissions().readonly()
    );
    Ok(ok_output(content, format!("Info {}", abs.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_diff_marks_changes() {
        let d = line_diff("a\nb\nc\n", "a\nB\nc\nd\n");
        let text: Vec<String> = d.iter().map(|l| format!("{}{}", l.kind, l.text)).collect();
        assert!(text.contains(&" a".to_string()));
        assert!(text.contains(&"-b".to_string()));
        assert!(text.contains(&"+B".to_string()));
        assert!(text.contains(&"+d".to_string()));
    }

    #[test]
    fn loose_match_ignores_trailing_spaces() {
        assert!(find_loose("foo  \nbar\nbaz\n", "foo\nbar").is_some());
        assert!(find_loose("foo\nbar", "nope").is_none());
    }

    #[test]
    fn human_sizes() {
        assert_eq!(human_size(500), "500 B");
        assert_eq!(human_size(2048), "2.0 KB");
    }
}
