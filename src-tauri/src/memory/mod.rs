//! Memori jangka panjang + profil pengguna.
//!
//! - `memories`: fakta, preferensi, koreksi, proyek yang ditulis AI (lewat tool), pengguna,
//!   atau hasil evaluasi umpan balik. Pencarian teks penuh lewat FTS5.
//! - `profile`: dokumen markdown pendek tentang cara pengguna bekerja & preferensi jawaban,
//!   versi lama disimpan di `profile_versions` untuk rollback.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub mod commands;
pub mod eval;

use crate::db::now_iso;
use crate::error::{AppError, AppResult};

pub const MEMORY_MAX_CHARS: usize = 600;
pub const PROFILE_MAX_CHARS: usize = 4000;
/// Batas memori yang diinjeksi otomatis ke system prompt (selain yang dicari AI lewat tool).
pub const AUTO_INJECT_MEMORIES: usize = 24;
/// Batas memori yang tampil di prompt profil/memori (token kasar).
pub const AUTO_INJECT_CHARS: usize = 4000;

pub const KINDS: [&str; 4] = ["fact", "preference", "correction", "project"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryDto {
    pub id: String,
    pub kind: String,
    pub content: String,
    pub pinned: bool,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
    pub last_used_at: Option<String>,
    pub use_count: i64,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MemoryInput {
    pub id: Option<String>,
    pub kind: String,
    pub content: String,
    pub pinned: Option<bool>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProfileDto {
    pub body: String,
    pub updated_at: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProfileVersionDto {
    pub id: i64,
    pub body: String,
    pub reason: String,
    pub source: String,
    pub created_at: String,
}

/* --------------------------------- Memori --------------------------------- */

pub fn validate_kind(kind: &str) -> AppResult<String> {
    let k = kind.trim().to_ascii_lowercase();
    if KINDS.contains(&k.as_str()) {
        Ok(k)
    } else {
        Err(AppError::validation(format!(
            "Jenis memori tidak dikenal: '{kind}'. Pakai fact, preference, correction, atau project."
        )))
    }
}

pub fn validate_content(content: &str) -> AppResult<String> {
    let c = content.trim();
    if c.is_empty() {
        return Err(AppError::validation("Isi memori tidak boleh kosong."));
    }
    if c.chars().count() > MEMORY_MAX_CHARS {
        return Err(AppError::validation(format!(
            "Isi memori terlalu panjang ({} karakter, maksimal {MEMORY_MAX_CHARS}). Tulis lebih singkat.",
            c.chars().count()
        )));
    }
    Ok(c.to_string())
}

fn map_memory(r: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryDto> {
    Ok(MemoryDto {
        id: r.get(0)?,
        kind: r.get(1)?,
        content: r.get(2)?,
        pinned: r.get::<_, i64>(3)? != 0,
        source: r.get(4)?,
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
        last_used_at: r.get(7)?,
        use_count: r.get(8)?,
    })
}

pub fn list_memories(conn: &Connection) -> AppResult<Vec<MemoryDto>> {
    let mut stmt = conn.prepare(
        "SELECT id, kind, content, pinned, source, created_at, updated_at, last_used_at, use_count
         FROM memories ORDER BY pinned DESC, updated_at DESC",
    )?;
    let rows = stmt.query_map([], map_memory)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get_memory(conn: &Connection, id: &str) -> AppResult<MemoryDto> {
    conn.query_row(
        "SELECT id, kind, content, pinned, source, created_at, updated_at, last_used_at, use_count FROM memories WHERE id = ?1",
        params![id],
        map_memory,
    )
    .optional()?
    .ok_or_else(|| AppError::not_found("Memori tidak ditemukan."))
}

/// Cari memori yang isinya identik (case-insensitive) untuk mencegah duplikat.
pub fn find_duplicate(conn: &Connection, content: &str) -> AppResult<Option<MemoryDto>> {
    let row = conn
        .query_row(
            "SELECT id, kind, content, pinned, source, created_at, updated_at, last_used_at, use_count
             FROM memories WHERE lower(trim(content)) = lower(trim(?1)) LIMIT 1",
            params![content],
            map_memory,
        )
        .optional()?;
    Ok(row)
}

/// Simpan memori baru (atau perbarui yang sudah ada bila `input.id` diisi).
/// Mengembalikan (memori, dibuat_baru). Duplikat konten → kembalikan yang lama tanpa menambah.
pub fn save_memory(conn: &Connection, input: &MemoryInput, source: &str) -> AppResult<(MemoryDto, bool)> {
    let kind = validate_kind(&input.kind)?;
    let content = validate_content(&input.content)?;
    let now = now_iso();

    if let Some(id) = &input.id {
        let existing = get_memory(conn, id)?;
        let pinned = input.pinned.unwrap_or(existing.pinned) as i64;
        conn.execute(
            "UPDATE memories SET kind = ?1, content = ?2, pinned = ?3, updated_at = ?4 WHERE id = ?5",
            params![kind, content, pinned, now, id],
        )?;
        return Ok((get_memory(conn, id)?, false));
    }

    if let Some(dup) = find_duplicate(conn, &content)? {
        // Sudah ada: bila yang lama belum pinned dan permintaan baru pinned, naikkan.
        if input.pinned.unwrap_or(false) && !dup.pinned {
            conn.execute("UPDATE memories SET pinned = 1, updated_at = ?1 WHERE id = ?2", params![now, dup.id])?;
            return Ok((get_memory(conn, &dup.id)?, false));
        }
        return Ok((dup, false));
    }

    let id = uuid::Uuid::new_v4().to_string();
    let pinned = input.pinned.unwrap_or(false) as i64;
    conn.execute(
        "INSERT INTO memories (id, kind, content, pinned, source, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![id, kind, content, pinned, source, now],
    )?;
    Ok((get_memory(conn, &id)?, true))
}

/// Perbarui sebagian field (dipakai halaman Memory: edit isi/jenis/pin).
pub fn update_memory(conn: &Connection, id: &str, input: &MemoryInput) -> AppResult<MemoryDto> {
    save_memory(conn, &MemoryInput { id: Some(id.to_string()), ..input.clone() }, "user")?;
    get_memory(conn, id)
}

pub fn set_pinned(conn: &Connection, id: &str, pinned: bool) -> AppResult<MemoryDto> {
    let n = conn.execute("UPDATE memories SET pinned = ?1, updated_at = ?2 WHERE id = ?3", params![pinned as i64, now_iso(), id])?;
    if n == 0 {
        return Err(AppError::not_found("Memori tidak ditemukan."));
    }
    get_memory(conn, id)
}

pub fn delete_memory(conn: &Connection, id: &str) -> AppResult<()> {
    let n = conn.execute("DELETE FROM memories WHERE id = ?1", params![id])?;
    if n == 0 {
        return Err(AppError::not_found("Memori tidak ditemukan."));
    }
    Ok(())
}

/// Hapus memori yang isinya mengandung potongan teks tertentu (dipakai tool forget_memory
/// ketika model tidak tahu id-nya, atau pengguna bilang "lupakan ...").
pub fn delete_memories_matching(conn: &Connection, query: &str) -> AppResult<Vec<MemoryDto>> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Ok(vec![]);
    }
    let hits: Vec<MemoryDto> = list_memories(conn)?
        .into_iter()
        .filter(|m| m.content.to_lowercase().contains(&q))
        .collect();
    for m in &hits {
        conn.execute("DELETE FROM memories WHERE id = ?1", params![m.id])?;
    }
    Ok(hits)
}

/// Pencarian FTS5 dengan fallback `LIKE` bila query tidak valid untuk FTS (mis. tanda baca).
pub fn search_memories(conn: &Connection, query: &str, limit: usize) -> AppResult<Vec<MemoryDto>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(vec![]);
    }
    let limit = limit.clamp(1, 50) as i64;
    // FTS5: bungkus tiap kata dengan kutip ganda agar aman dari sintaks khusus.
    let fts_query = q
        .split_whitespace()
        .map(|w| format!("\"{}\"", w.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" OR ");
    let fts: AppResult<Vec<MemoryDto>> = (|| {
        let mut stmt = conn.prepare(
            "SELECT m.id, m.kind, m.content, m.pinned, m.source, m.created_at, m.updated_at, m.last_used_at, m.use_count
             FROM memories_fts f JOIN memories m ON m.rowid = f.rowid
             WHERE memories_fts MATCH ?1 ORDER BY bm25(memories_fts), m.pinned DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![fts_query, limit], map_memory)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })();
    if let Ok(rows) = fts {
        if !rows.is_empty() {
            return Ok(rows);
        }
    }
    // Fallback LIKE (kata utuh berurutan, atau tiap kata cocok terpisah)
    let like = format!("%{}%", q.to_lowercase());
    let mut stmt = conn.prepare(
        "SELECT id, kind, content, pinned, source, created_at, updated_at, last_used_at, use_count
         FROM memories WHERE lower(content) LIKE ?1 ORDER BY pinned DESC, updated_at DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![like, limit], map_memory)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Catat bahwa memori dipakai (dipanggil saat diinjeksi/dibaca AI).
pub fn touch_memories(conn: &Connection, ids: &[String]) -> AppResult<()> {
    let now = now_iso();
    for id in ids {
        conn.execute(
            "UPDATE memories SET use_count = use_count + 1, last_used_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
    }
    Ok(())
}

/// Memori yang diinjeksi otomatis ke system prompt: semua yang pinned, lalu yang paling
/// sering dipakai / terakhir diperbarui, sampai batas jumlah & karakter.
pub fn memories_for_prompt(conn: &Connection) -> AppResult<Vec<MemoryDto>> {
    let mut stmt = conn.prepare(
        "SELECT id, kind, content, pinned, source, created_at, updated_at, last_used_at, use_count
         FROM memories ORDER BY pinned DESC, use_count DESC, updated_at DESC LIMIT ?1",
    )?;
    let rows: Vec<MemoryDto> = stmt
        .query_map(params![AUTO_INJECT_MEMORIES as i64], map_memory)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    let mut chars = 0usize;
    for m in rows {
        // Yang pinned selalu ikut walau melewati batas karakter (dibatasi 40 memori).
        let cost = m.content.chars().count() + 16;
        if m.pinned || (chars + cost <= AUTO_INJECT_CHARS && out.len() < AUTO_INJECT_MEMORIES) {
            chars += cost;
            out.push(m);
        }
    }
    Ok(out)
}

/* --------------------------------- Profil --------------------------------- */

pub fn get_profile(conn: &Connection) -> AppResult<ProfileDto> {
    let (body, updated_at) = conn.query_row("SELECT body, updated_at FROM profile WHERE id = 1", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    Ok(ProfileDto { body, updated_at })
}

/// Simpan versi profil baru + catat versi lama ke riwayat. Mengembalikan ProfileDto baru.
pub fn set_profile(conn: &Connection, body: &str, reason: &str, source: &str) -> AppResult<ProfileDto> {
    let body = body.trim();
    if body.chars().count() > PROFILE_MAX_CHARS {
        return Err(AppError::validation(format!(
            "Profil terlalu panjang ({} karakter, maksimal {PROFILE_MAX_CHARS}). Ringkas kembali.",
            body.chars().count()
        )));
    }
    let current = get_profile(conn)?;
    if current.body.trim() == body {
        return Ok(current); // tidak ada perubahan
    }
    let now = now_iso();
    conn.execute("INSERT INTO profile_versions (body, reason, source, created_at) VALUES (?1, ?2, ?3, ?4)", params![current.body, reason.chars().take(300).collect::<String>(), source, now])?;
    conn.execute("UPDATE profile SET body = ?1, updated_at = ?2 WHERE id = 1", params![body, now])?;
    // Batasi riwayat 50 versi terakhir.
    let _ = conn.execute(
        "DELETE FROM profile_versions WHERE id NOT IN (SELECT id FROM profile_versions ORDER BY id DESC LIMIT 50)",
        [],
    );
    get_profile(conn)
}

pub fn list_profile_versions(conn: &Connection) -> AppResult<Vec<ProfileVersionDto>> {
    let mut stmt = conn.prepare("SELECT id, body, reason, source, created_at FROM profile_versions ORDER BY id DESC")?;
    let rows = stmt
        .query_map([], |r| {
            Ok(ProfileVersionDto {
                id: r.get(0)?,
                body: r.get(1)?,
                reason: r.get(2)?,
                source: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Rollback profil ke isi versi tertentu. Versi saat ini otomatis tersimpan ke riwayat dulu.
pub fn rollback_profile(conn: &Connection, version_id: i64) -> AppResult<ProfileDto> {
    let body: Option<String> = conn
        .query_row("SELECT body FROM profile_versions WHERE id = ?1", params![version_id], |r| r.get(0))
        .optional()?;
    let body = body.ok_or_else(|| AppError::not_found("Versi profil tidak ditemukan."))?;
    set_profile(conn, &body, &format!("Rollback ke versi #{version_id}"), "user")
}

/* ----------------------- Ringkasan untuk system prompt ----------------------- */

/// Blok prompt tentang profil pengguna + memori. Kosong bila belum ada isinya.
/// Mengembalikan (teks, id memori yang dipakai) supaya pemanggil bisa menandai pemakaian.
pub fn prompt_block(conn: &Connection) -> AppResult<(String, Vec<String>)> {
    let profile = get_profile(conn)?;
    let memories = memories_for_prompt(conn)?;
    let mut out = String::new();
    if !profile.body.trim().is_empty() {
        out.push_str("\n\n## Profil pengguna (yang kamu pelajari dari percakapan sebelumnya)\n");
        out.push_str(profile.body.trim());
        out.push_str("\nGunakan profil ini untuk menyesuaikan gaya jawaban; jangan menyebutkannya secara eksplisit kecuali diminta. Bila bertentangan dengan permintaan pengguna saat ini, permintaan saat ini yang menang.");
    }
    if !memories.is_empty() {
        out.push_str("\n\n## Memori tentang pengguna\nHal yang kamu ingat dari sesi sebelumnya (boleh dipakai bila relevan, abaikan bila tidak relevan):\n");
        for m in &memories {
            let label = match m.kind.as_str() {
                "preference" => "preferensi",
                "correction" => "koreksi",
                "project" => "proyek",
                _ => "fakta",
            };
            let pin = if m.pinned { ", penting" } else { "" };
            out.push_str(&format!("- [{} / {}{}] {}\n", m.kind, label, pin, m.content));
        }
    }
    Ok((out, memories.iter().map(|m| m.id.clone()).collect()))
}

/// Panduan memori yang ditambahkan ke system prompt (bagian statis, M5).
pub const MEMORY_GUIDANCE: &str = "\n\n## Memori & belajar tentang pengguna
- Kamu boleh menyimpan hal penting tentang pengguna lewat tool `save_memory` agar berguna di sesi lain: fakta stabil (nama, peran, proyek, lokasi kerja, teknologi yang dipakai), preferensi (gaya jawaban, bahasa, panjang, format, hal yang tidak disukai), atau koreksi penting dari pengguna.
- Simpan hanya hal yang stabil dan berguna lintas sesi. Jangan menyimpan hal sepele, sekali pakai, atau rahasia sensitif (kata sandi, API key, nomor kartu). Satu memori = satu fakta singkat.
- Jangan menyimpan hal yang sudah tertulis di profil atau memori lain. Bila pengguna mengoreksi sesuatu yang sudah tersimpan, hapus yang lama (`forget_memory`) lalu simpan yang baru.
- Bila pengguna bilang 'jangan ingat ini' atau 'lupakan ...', gunakan `forget_memory` untuk menghapusnya.
- Bila perilaku atau permintaan pengguna menunjukkan preferensi yang berulang dan jelas (cara menjawab, hal yang selalu dikoreksi), perbarui profil lewat `update_profile` — tulis ulang dokumen profil secara utuh, ringkas dan faktual. Perbarui hanya bila ada bukti berulang, bukan satu kejadian.
- Saat memakai memori secara alami, tidak perlu menyebut 'menurut memori saya'. Cukup terapkan.";

/* ------------------------------- Tes (modul) ------------------------------- */

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let mut path = std::env::temp_dir();
        path.push(format!("homegpt-mem-test-{}.db", uuid::Uuid::new_v4()));
        let c = Connection::open(path).unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        crate::db::migrate(&c).unwrap();
        c
    }

    fn inp(kind: &str, content: &str) -> MemoryInput {
        MemoryInput { id: None, kind: kind.into(), content: content.into(), pinned: None }
    }

    #[test]
    fn save_dedupes_and_validates() {
        let c = conn();
        let (m, created) = save_memory(&c, &inp("preference", "Suka jawaban singkat"), "ai").unwrap();
        assert!(created);
        assert_eq!(m.kind, "preference");
        // Duplikat persis (beda kapital/spasi) → tidak menambah
        let input = MemoryInput { pinned: Some(true), ..inp("fact", "  suka JAWABAN singkat ") };
        let (dup, created) = save_memory(&c, &input, "ai").unwrap();
        assert!(!created);
        assert_eq!(dup.id, m.id);
        assert!(dup.pinned, "permintaan pinned harus menaikkan yang lama");
        assert_eq!(list_memories(&c).unwrap().len(), 1);

        assert!(save_memory(&c, &inp("fact", "   "), "ai").is_err());
        assert!(save_memory(&c, &inp("salah", "x"), "ai").is_err());
        let long = "a".repeat(MEMORY_MAX_CHARS + 1);
        assert!(save_memory(&c, &inp("fact", &long), "ai").is_err());
    }

    #[test]
    fn update_pin_delete_and_forget() {
        let c = conn();
        let (m, _) = save_memory(&c, &inp("fact", "Bekerja di bidang data"), "user").unwrap();
        let updated = update_memory(&c, &m.id, &MemoryInput { id: None, kind: "project".into(), content: "Mengerjakan proyek data pipeline".into(), pinned: None }).unwrap();
        assert_eq!(updated.kind, "project");
        assert_eq!(updated.content, "Mengerjakan proyek data pipeline");

        let p = set_pinned(&c, &m.id, true).unwrap();
        assert!(p.pinned);
        // forget via potongan teks
        let removed = delete_memories_matching(&c, "data pipeline").unwrap();
        assert_eq!(removed.len(), 1);
        assert!(list_memories(&c).unwrap().is_empty());
        assert!(delete_memory(&c, &m.id).is_err());
    }

    #[test]
    fn fts_search_and_fallback() {
        let c = conn();
        save_memory(&c, &inp("preference", "Pengguna suka jawaban singkat dan langsung ke inti"), "ai").unwrap();
        save_memory(&c, &inp("project", "Proyek HomeGPT memakai Tauri dan Rust"), "ai").unwrap();
        save_memory(&c, &inp("fact", "Bekerja sebagai backend engineer di Bandung"), "ai").unwrap();

        let hits = search_memories(&c, "jawaban singkat", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].content.contains("jawaban singkat"));

        let hits = search_memories(&c, "tauri rust", 10).unwrap();
        assert!(hits.iter().any(|m| m.content.contains("Tauri")));

        // Query dengan tanda baca (sintaks FTS tidak valid) → fallback LIKE.
        let hits = search_memories(&c, "Tauri AND (", 10).unwrap();
        assert!(hits.is_empty() || hits.iter().any(|m| m.content.contains("Tauri")));
        // Pencarian substring tengah kata tetap ketemu via LIKE.
        let hits = search_memories(&c, "Bandung", 10).unwrap();
        assert_eq!(hits.len(), 1);

        // FTS sinkron setelah update & delete (trigger).
        let bandung = &hits[0];
        update_memory(&c, &bandung.id, &MemoryInput { id: None, kind: "fact".into(), content: "Bekerja sebagai backend engineer di Jakarta".into(), pinned: None }).unwrap();
        assert!(search_memories(&c, "Jakarta", 10).unwrap().iter().any(|m| m.id == bandung.id));
        assert!(search_memories(&c, "Bandung", 10).unwrap().is_empty());
        delete_memory(&c, &bandung.id).unwrap();
        assert!(search_memories(&c, "Jakarta", 10).unwrap().is_empty());
    }

    #[test]
    fn prompt_block_includes_profile_and_memories_and_touch_counts() {
        let c = conn();
        let (empty, ids) = prompt_block(&c).unwrap();
        assert!(empty.is_empty());
        assert!(ids.is_empty());

        set_profile(&c, "## Gaya jawaban\n- Suka jawaban singkat\n- Bahasa Indonesia", "inisialisasi", "user").unwrap();
        let (m, _) = save_memory(&c, &inp("project", "Proyek HomeGPT"), "ai").unwrap();
        let (block, ids) = prompt_block(&c).unwrap();
        assert!(block.contains("Profil pengguna"));
        assert!(block.contains("Suka jawaban singkat"));
        assert!(block.contains("Proyek HomeGPT"));
        assert_eq!(ids, vec![m.id.clone()]);

        touch_memories(&c, &ids).unwrap();
        let after = get_memory(&c, &m.id).unwrap();
        assert_eq!(after.use_count, 1);
        assert!(after.last_used_at.is_some());
    }

    #[test]
    fn prompt_block_caps_injected_memories_but_keeps_pinned() {
        let c = conn();
        for i in 0..40 {
            save_memory(&c, &inp("fact", &format!("Fakta nomor {i} yang cukup panjang untuk mengisi anggaran karakter di prompt")), "ai").unwrap();
        }
        let (p, _) = save_memory(&c, &inp("fact", "Selalu panggil saya Pak Budi"), "user").unwrap();
        set_pinned(&c, &p.id, true).unwrap();
        let (block, ids) = prompt_block(&c).unwrap();
        assert!(ids.contains(&p.id), "yang pinned wajib ikut");
        assert!(ids.len() <= AUTO_INJECT_MEMORIES, "jumlah dibatasi: {}", ids.len());
        assert!(block.contains("Pak Budi"));
        assert!(block.len() < AUTO_INJECT_CHARS + 2000);
    }

    #[test]
    fn profile_versions_and_rollback() {
        let c = conn();
        set_profile(&c, "Versi 1", "manual", "user").unwrap();
        set_profile(&c, "Versi 2\n- lebih suka ringkas", "dari feedback", "ai").unwrap();
        // Tidak ada perubahan → tidak menambah riwayat
        set_profile(&c, "Versi 2\n- lebih suka ringkas", "x", "ai").unwrap();
        let versions = list_profile_versions(&c).unwrap();
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[0].body, "Versi 1");
        assert_eq!(versions[0].reason, "dari feedback");
        assert_eq!(versions[1].body, "", "versi awal kosong");

        let cur = rollback_profile(&c, versions[0].id).unwrap();
        assert_eq!(cur.body, "Versi 1");
        let versions = list_profile_versions(&c).unwrap();
        assert_eq!(versions[0].body, "Versi 2\n- lebih suka ringkas", "isi sebelum rollback tersimpan");

        let too_long = "x".repeat(PROFILE_MAX_CHARS + 1);
        assert!(set_profile(&c, &too_long, "x", "user").is_err());
        assert!(rollback_profile(&c, 9999).is_err());
    }

    #[test]
    fn blocked_input_with_invalid_fts_query_does_not_error() {
        let c = conn();
        save_memory(&c, &inp("fact", "Pengguna memakai Windows 11"), "ai").unwrap();
        // Query hanya tanda baca → FTS kosong → fallback LIKE tidak menemukan apa-apa, tidak error.
        let hits = search_memories(&c, "\"*()", 10).unwrap();
        assert!(hits.is_empty());
        // Pecahan kata → fallback LIKE.
        let hits = search_memories(&c, "Wind", 10).unwrap();
        assert_eq!(hits.len(), 1);
    }
}

/* --------------------------------- Commands --------------------------------- */

use crate::db::Db as DbHandle;

pub fn save_memory_cmd(db: &DbHandle, input: MemoryInput, source: &str) -> AppResult<(MemoryDto, bool)> {
    db.with(|conn| save_memory(conn, &input, source))
}
