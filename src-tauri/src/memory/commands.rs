//! Command memori, profil, dan umpan balik pengguna.

use tauri::State;

use crate::db::Db;
use crate::error::AppResult;
use crate::memory::{
    self, MemoryDto, MemoryInput, ProfileDto, ProfileVersionDto,
};

/* --------------------------------- Memori --------------------------------- */

#[tauri::command]
pub async fn memories_list(db: State<'_, Db>) -> AppResult<Vec<MemoryDto>> {
    db.with(|conn| memory::list_memories(conn))
}

/// Tambah (tanpa id) atau ubah (dengan id) memori dari halaman Memori. Sumber = "user".
#[tauri::command]
pub async fn memory_save(db: State<'_, Db>, input: MemoryInput) -> AppResult<MemoryDto> {
    // Halaman Memori: edit isi/jenis/pin langsung lewat update_memory.
    if input.id.is_some() {
        return db.with(|conn| memory::update_memory(conn, input.id.as_deref().unwrap_or(""), &input));
    }
    let (m, _created) = memory::save_memory_cmd(&db, input, "user")?;
    Ok(m)
}

#[tauri::command]
pub async fn memory_delete(db: State<'_, Db>, id: String) -> AppResult<()> {
    db.with(|conn| memory::delete_memory(conn, &id))
}

#[tauri::command]
pub async fn memory_pin(db: State<'_, Db>, id: String, pinned: bool) -> AppResult<MemoryDto> {
    db.with(|conn| memory::set_pinned(conn, &id, pinned))
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemorySearchResult {
    pub items: Vec<MemoryDto>,
}

#[tauri::command]
pub async fn memory_search(db: State<'_, Db>, query: String) -> AppResult<MemorySearchResult> {
    let limit = 30;
    db.with(|conn| Ok(MemorySearchResult { items: memory::search_memories(conn, &query, limit)? }))
}

/* --------------------------------- Profil --------------------------------- */

#[tauri::command]
pub async fn profile_get(db: State<'_, Db>) -> AppResult<ProfileDto> {
    db.with(|conn| memory::get_profile(conn))
}

/// Simpan profil manual dari halaman Memory (sumber = "user", wajib ada alasan versi).
#[tauri::command]
pub async fn profile_set(db: State<'_, Db>, body: String, reason: Option<String>) -> AppResult<ProfileDto> {
    let reason = reason.unwrap_or_else(|| "Diedit manual".into());
    db.with(|conn| memory::set_profile(conn, &body, &reason, "user"))
}

#[tauri::command]
pub async fn profile_versions(db: State<'_, Db>) -> AppResult<Vec<ProfileVersionDto>> {
    db.with(|conn| memory::list_profile_versions(conn))
}

#[tauri::command]
pub async fn profile_rollback(db: State<'_, Db>, version_id: i64) -> AppResult<ProfileDto> {
    db.with(|conn| memory::rollback_profile(conn, version_id))
}
