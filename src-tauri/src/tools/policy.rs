//! Kebijakan izin path untuk tool filesystem & terminal.
//!
//! Aturan (plan.md §5):
//! - Di dalam allowed roots: semua tool langsung jalan.
//! - Di luar roots: baca file di folder pengguna umum tetap boleh; tulis, hapus, pindah,
//!   dan terminal di luar roots minta izin (diputuskan pemanggil lewat `Decision::Ask`).
//! - Sistem kritis & folder aplikasi: selalu ditolak, tidak bisa di-approve.

use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Membaca file/folder (read_file, list_dir, glob, grep, file_info).
    Read,
    /// Mengubah filesystem (write_file, edit_file, create_dir, move_path, delete_path).
    Write,
    /// Menjalankan perintah (cwd atau path yang disebut di command).
    Exec,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

pub struct Policy {
    roots: Vec<PathBuf>,
    home: Option<PathBuf>,
}

impl Policy {
    pub fn new(roots: Vec<PathBuf>) -> Self {
        let home = dirs::home_dir();
        Self {
            roots: roots.into_iter().map(|r| normalize_for_compare(&r)).collect(),
            home,
        }
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Evaluasi path (sudah di-resolve ke absolut oleh pemanggil).
    /// `Access::Ask` berarti perlu izin pengguna sekali klik.
    pub fn check(&self, target: &Path, access: Access) -> Decision {
        let norm = normalize_for_compare(target);
        if self.is_denied(&norm) {
            return Decision::Deny;
        }
        if self.is_inside_any_root(&norm) {
            return Decision::Allow;
        }
        if self.is_inside_user_area(&norm) && access == Access::Read {
            return Decision::Allow;
        }
        Decision::Ask
    }

    fn is_inside_any_root(&self, norm: &Path) -> bool {
        self.roots.iter().any(|r| norm.starts_with(r))
    }

    /// Folder pengguna umum (Documents, Downloads, Desktop, Pictures, Videos, Music, home).
    /// Membaca di sini tidak perlu izin; menulis tetap minta izin kecuali di dalam root.
    fn is_inside_user_area(&self, norm: &Path) -> bool {
        let Some(home) = &self.home else { return false };
        let home = normalize_for_compare(home);
        if !norm.starts_with(&home) {
            return false;
        }
        // Home sendiri boleh dibaca selama bukan di dalam folder terlarang (sudah dicek).
        // Tapi tautan di dalam home ke path luar (sudah di-resolve) tidak sampai ke sini.
        true
    }

    /// Path yang selalu ditolak: sistem operasi, program, folder app & datanya.
    fn is_denied(&self, norm: &Path) -> bool {
        let lower = norm.to_string_lossy().replace('/', "\\").to_ascii_lowercase();

        #[cfg(windows)]
        {
            let sys_drive = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
            let sys_drive = sys_drive.to_ascii_lowercase();

            // Windows & subfoldernya
            if lower == sys_drive || lower.starts_with(&format!("{sys_drive}\\") ) || lower == "c:\\windows" || lower.starts_with("c:\\windows\\") {
                return true;
            }
            // Program Files / ProgramData / sistem volume
            for p in [
                "c:\\program files",
                "c:\\program files (x86)",
                "c:\\programdata",
                "c:\\system volume information",
                "c:\\$recycle.bin",
            ] {
                if lower == p || lower.starts_with(&format!("{p}\\")) {
                    return true;
                }
            }
        }

        // Folder aplikasi HomeGPT sendiri: kode app yang sedang berjalan & data pengguna.
        if let Ok(exe) = std::env::current_exe() {
            let exe = normalize_for_compare(&exe);
            if let Some(dir) = exe.parent() {
                if norm.starts_with(dir) {
                    return true;
                }
            }
        }
        if let Some(data) = dirs::data_dir() {
            let data = normalize_for_compare(&data.join("homegpt"));
            if norm.starts_with(&data) {
                return true;
            }
        }

        // Hive registry (sebagai path relatif)
        if lower.contains("\\registry\\") || lower.starts_with("hkey_") || lower.starts_with("hkcu\\") || lower.starts_with("hklm\\") {
            return true;
        }
        false
    }
}

/// Resolve path menjadi absolut tanpa menyentuh disk: gabungkan dengan cwd, buang `.` dan `..`.
/// Symlink/junction yang sudah ada juga di-resolve sedapat mungkin (canonicalize bila ada).
pub fn resolve_path(cwd: &Path, raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Path tidak boleh kosong.".into());
    }
    if trimmed.contains('\0') {
        return Err("Path mengandung karakter yang tidak valid.".into());
    }
    let p = Path::new(trimmed);
    let joined = if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    };
    let abs = absolutize(&joined);
    // Resolve symlink/junction untuk path yang sudah ada (mencegah escape lewat link).
    if let Ok(canon) = std::fs::canonicalize(&abs) {
        return Ok(strip_verbatim(&canon));
    }
    // Belum ada (mis. file yang akan dibuat): canonicalize leluhur terdekat yang ada.
    let mut existing = abs.clone();
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                suffix.push(name.to_os_string());
                existing = parent.to_path_buf();
            }
            _ => break,
        }
    }
    let mut base = std::fs::canonicalize(&existing).map(|p| strip_verbatim(&p)).unwrap_or(existing);
    for s in suffix.into_iter().rev() {
        base.push(s);
    }
    Ok(base)
}

/// Versi leksikal (tanpa filesystem) untuk input command dan path yang mungkin belum ada.
fn absolutize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn strip_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    // Windows canonicalize mengembalikan \\?\C:\... — buang prefix \\?\ supaya perbandingan & tampilan konsisten.
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        if !rest.starts_with("UNC\\") {
            return PathBuf::from(rest);
        }
    }
    p.to_path_buf()
}

fn normalize_for_compare(p: &Path) -> PathBuf {
    let absolut = absolutize(&strip_verbatim(p));
    #[cfg(windows)]
    {
        // Perbandingan case-insensitive di Windows.
        PathBuf::from(absolut.to_string_lossy().to_lowercase())
    }
    #[cfg(not(windows))]
    {
        absolut
    }
}

/// Cari path yang disebut di dalam string command (Windows-style absolute, UNC, atau `~`).
/// Dipakai untuk menghentikan command yang menunjuk ke sistem kritis.
pub fn mentioned_paths(command: &str) -> Vec<String> {
    let bytes: Vec<char> = command.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote: Option<char> = None;
    let flush = |cur: &mut String, out: &mut Vec<String>| {
        let t = cur.trim_matches(|c: char| c == '"' || c == '\'' || c == ';' || c == ',' || c == ')').to_string();
        if t.len() >= 3 {
            out.push(t);
        }
        cur.clear();
    };
    for &c in &bytes {
        if let Some(q) = in_quote {
            if c == q {
                in_quote = None;
            }
            cur.push(c);
            continue;
        }
        if c == '"' || c == '\'' {
            in_quote = Some(c);
            cur.push(c);
            continue;
        }
        if c == ' ' || c == '\t' || c == '\n' {
            flush(&mut cur, &mut out);
        } else {
            cur.push(c);
        }
    }
    flush(&mut cur, &mut out);

    // Ambil bagian yang tampak seperti path absolut atau berawalan ~
    out.into_iter()
        .flat_map(|tok| {
            let mut parts = Vec::new();
            // token bisa berisi "-Path=C:\..." atau "dir=C:\..."
            for piece in tok.split(|c| c == '=' || c == '>') {
                let p = piece.trim_matches(|c: char| c == '"' || c == '\'');
                if is_path_like(p) {
                    parts.push(p.to_string());
                }
            }
            parts
        })
        .collect()
}

fn is_path_like(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
        return true;
    }
    if s.starts_with(r"\\") || s.starts_with("~/") || s.starts_with("~\\") {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("homegpt-policy-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn inside_root_is_allowed_for_everything() {
        let root = temp_dir("root");
        let policy = Policy::new(vec![root.clone()]);
        let target = root.join("sub").join("..").join("file.txt");
        assert_eq!(policy.check(&target, Access::Read), Decision::Allow);
        assert_eq!(policy.check(&target, Access::Write), Decision::Allow);
        assert_eq!(policy.check(&root, Access::Exec), Decision::Allow);
    }

    #[test]
    fn outside_root_write_asks_but_read_in_home_allowed() {
        let root = temp_dir("root");
        let other = temp_dir("other");
        let policy = Policy::new(vec![root.clone()]);
        // temp dir biasanya di bawah profil pengguna → baca boleh, tulis minta izin.
        if let Some(home) = dirs::home_dir() {
            if other.starts_with(&home) {
                assert_eq!(policy.check(&other.join("x.txt"), Access::Read), Decision::Allow);
            }
        }
        assert_eq!(policy.check(&other.join("x.txt"), Access::Write), Decision::Ask);
        assert_eq!(policy.check(&other.join("x.txt"), Access::Exec), Decision::Ask);
    }

    #[test]
    fn drive_root_outside_home_asks_for_read_too() {
        let root = temp_dir("root");
        let policy = Policy::new(vec![root]);
        let target = PathBuf::from(r"Z:\data\file.txt");
        // Di luar home dan di luar root → baca pun minta izin (bukan deny, bukan allow).
        assert_eq!(policy.check(&target, Access::Read), Decision::Ask);
    }

    #[test]
    fn critical_paths_always_denied() {
        let root = temp_dir("root");
        let policy = Policy::new(vec![root]);
        #[cfg(windows)]
        {
            assert_eq!(policy.check(Path::new(r"C:\Windows\System32\drivers\etc\hosts"), Access::Read), Decision::Deny);
            assert_eq!(policy.check(Path::new(r"C:\Program Files\app\a.txt"), Access::Write), Decision::Deny);
            assert_eq!(policy.check(Path::new(r"C:\ProgramData\Microsoft\x"), Access::Read), Decision::Deny);
        }
        let data = dirs::data_dir().unwrap().join("homegpt").join("homegpt.db");
        assert_eq!(policy.check(&data, Access::Read), Decision::Deny);
    }

    #[test]
    fn dot_dot_cannot_escape_root() {
        let root = temp_dir("root");
        let policy = Policy::new(vec![root.clone()]);
        // Naik berkali-kali dengan ".." dari dalam root tidak boleh berakhir sebagai Allow:
        // hasilnya entah minta izin (folder lain di home) atau ditolak (jika mendarat di sistem kritis).
        for target in ["..\\..\\..\\..\\Windows\\System32", "..\\..\\..\\..\\..\\..\\..\\..\\Windows\\System32", "../../../../../../etc/passwd"] {
            let resolved = resolve_path(&root, target).unwrap();
            let decision = policy.check(&resolved, Access::Write);
            assert_ne!(decision, Decision::Allow, "path keluar root tidak boleh Allow: {} -> {}", target, resolved.display());
        }
        #[cfg(windows)]
        assert_eq!(policy.check(std::path::Path::new(r"C:\Windows\System32"), Access::Write), Decision::Deny);
    }

    #[test]
    fn resolve_relative_and_empty() {
        let root = temp_dir("root");
        let file = root.join("a.txt");
        std::fs::write(&file, "x").unwrap();
        let r = resolve_path(&root, "a.txt").unwrap();
        assert!(r.ends_with("a.txt"));
        assert!(resolve_path(&root, "   ").is_err());
        let new_file = resolve_path(&root, "baru\\dalam\\b.txt").unwrap();
        assert!(new_file.ends_with("b.txt"));
        assert!(new_file.starts_with(&resolve_path(&root, ".").unwrap()));
    }

    #[test]
    fn mentioned_paths_extracts_windows_paths() {
        let got = mentioned_paths(r#"Remove-Item -Path "C:\Windows\System32\x.dll" -Force; echo C:\Users\me\a.txt"#);
        assert!(got.iter().any(|p| p.contains(r"C:\Windows\System32\x.dll")));
        assert!(got.iter().any(|p| p == r"C:\Users\me\a.txt"));
        let none = mentioned_paths("Get-ChildItem -Recurse | Select-Object Name");
        assert!(none.is_empty());
    }
}
