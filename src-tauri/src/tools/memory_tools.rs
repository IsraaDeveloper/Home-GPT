//! Tool memori & profil yang dipanggil AI lewat agent loop:
//! `save_memory`, `forget_memory`, `memory_search`, `read_profile`, `update_profile`.

use serde_json::{json, Value};

use crate::memory as mem;
use crate::tools::{ToolCtx, ToolError, ToolOutcome};

fn need_db<'a>(ctx: &'a ToolCtx<'_>) -> Result<&'a crate::db::Db, ToolError> {
    ctx.db.ok_or_else(|| ToolError::new("internal", "Database tidak tersedia untuk tool memori."))
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "preference" => "preferensi",
        "correction" => "koreksi",
        "project" => "proyek",
        _ => "fakta",
    }
}

/// Boleh AI menulis memori? Mengikuti setelan `memory_auto` (default aktif).
pub fn auto_memory_enabled(ctx: &ToolCtx<'_>) -> bool {
    match ctx.db {
        Some(db) => db
            .with(|conn| {
                let v: Option<String> = conn
                    .query_row("SELECT value FROM settings WHERE key = 'memory_auto'", [], |r| r.get(0))
                    .ok();
                Ok(v)
            })
            .ok()
            .flatten()
            .map(|v| v != "0" && v != "false")
            .unwrap_or(true),
        None => true,
    }
}

pub async fn save_memory(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let db = need_db(ctx)?;
    if !auto_memory_enabled(ctx) {
        return Err(ToolError::new(
            "denied",
            "Menulis memori otomatis dimatikan oleh pengguna. Jangan menyimpan memori; minta pengguna mengaktifkannya di halaman Memori bila perlu.",
        ));
    }
    let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("fact");
    let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
    let pinned = args.get("pinned").and_then(|v| v.as_bool()).unwrap_or(false);

    let saved = db
        .with(|conn| {
            let input = mem::MemoryInput { id: None, kind: kind.to_string(), content: content.to_string(), pinned: Some(pinned) };
            let (m, created) = mem::save_memory(conn, &input, "ai")?;
            Ok((m, created, mem::list_memories(conn)?.len()))
        })
        .map_err(|e| ToolError::new("validation", e.message))?;
    let (m, created, total) = saved;

    let text = if created {
        format!("Memori disimpan ({} / {}): \"{}\". Total {} memori.", m.kind, kind_label(&m.kind), m.content, total)
    } else {
        format!("Memori serupa sudah ada ({}): \"{}\". Tidak ditambahkan lagi.", m.kind, m.content)
    };
    Ok(ToolOutcome {
        ok: true,
        content: text,
        preview: if created { format!("Simpan memori: {}", truncate(&m.content, 44)) } else { "Memori sudah ada".into() },
        data: Some(json!({"kind": "memory", "action": "save", "created": created, "memory": m, "total": total})),
        cancelled: false,
    })
}

pub async fn forget_memory(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let db = need_db(ctx)?;
    let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if id.is_empty() && content.is_empty() {
        return Err(ToolError::new("validation", "Isi 'id' atau 'content' (potongan isi memori) yang ingin dihapus."));
    }

    let removed = db
        .with(|conn| {
            if !id.is_empty() {
                let m = mem::get_memory(conn, &id)?;
                mem::delete_memory(conn, &id)?;
                Ok(vec![m])
            } else {
                mem::delete_memories_matching(conn, &content)
            }
        })
        .map_err(|e| ToolError::new("not_found", e.message))?;

    let text = if removed.is_empty() {
        format!("Tidak ada memori yang cocok dengan \"{}\". Tidak ada yang dihapus.", content)
    } else {
        let lines: Vec<String> = removed.iter().map(|m| format!("- [{}] {}", m.kind, m.content)).collect();
        format!("{} memori dihapus:\n{}", removed.len(), lines.join("\n"))
    };
    Ok(ToolOutcome {
        ok: true,
        content: text,
        preview: if removed.is_empty() { "Tidak ada memori cocok".into() } else { format!("Lupakan {} memori", removed.len()) },
        data: Some(json!({"kind": "memory", "action": "forget", "removed": removed})),
        cancelled: false,
    })
}

pub async fn memory_search(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let db = need_db(ctx)?;
    let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("").trim();
    if query.is_empty() {
        return Err(ToolError::new("validation", "Field 'query' wajib diisi."));
    }
    let items = db.with(|conn| mem::search_memories(conn, query, 20)).map_err(|e| ToolError::new("internal", e.message))?;
    // Tandai pemakaian untuk yang dikembalikan.
    let ids: Vec<String> = items.iter().map(|m| m.id.clone()).collect();
    let _ = db.with(|conn| mem::touch_memories(conn, &ids));
    let content = if items.is_empty() {
        format!("Tidak ada memori yang cocok dengan \"{query}\".")
    } else {
        let mut s = String::new();
        for m in &items {
            s.push_str(&format!(
                "- id:{} [{}]{} {}\n",
                m.id,
                m.kind,
                if m.pinned { " (pinned)" } else { "" },
                m.content
            ));
        }
        s
    };
    Ok(ToolOutcome {
        ok: true,
        content,
        preview: format!("Cari memori \"{}\": {} hasil", truncate(query, 24), items.len()),
        data: Some(json!({"kind": "memory", "action": "search", "count": items.len()})),
        cancelled: false,
    })
}

pub async fn read_profile(ctx: &ToolCtx<'_>, _args: &Value) -> Result<ToolOutcome, ToolError> {
    let db = need_db(ctx)?;
    let profile = db.with(|conn| mem::get_profile(conn)).map_err(|e| ToolError::new("internal", e.message))?;
    let body = if profile.body.trim().is_empty() { "(profil masih kosong)" } else { profile.body.trim() };
    Ok(ToolOutcome {
        ok: true,
        content: format!("Profil pengguna saat ini (diperbarui {}):\n\n{}", profile.updated_at, body),
        preview: "Baca profil pengguna".into(),
        data: Some(json!({"kind": "profile", "action": "read"})),
        cancelled: false,
    })
}

pub async fn update_profile(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let db = need_db(ctx)?;
    if !auto_memory_enabled(ctx) {
        return Err(ToolError::new(
            "denied",
            "Pembaruan profil otomatis dimatikan oleh pengguna. Jangan mengubah profil.",
        ));
    }
    let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
    let reason = args.get("reason").and_then(|v| v.as_str()).unwrap_or("Diperbarui oleh HomeGPT").trim().to_string();
    if body.trim().is_empty() {
        return Err(ToolError::new("validation", "Field 'body' (isi profil lengkap) wajib diisi. Untuk mengosongkan, minta pengguna melakukannya di halaman Memori."));
    }
    let before = db.with(|conn| mem::get_profile(conn)).map_err(|e| ToolError::new("internal", e.message))?;
    let saved = db
        .with(|conn| mem::set_profile(conn, body, &reason, "ai"))
        .map_err(|e| ToolError::new("validation", e.message))?;
    let changed = before.body.trim() != saved.body.trim();
    let content = if changed {
        format!(
            "Profil pengguna diperbarui (versi lama disimpan, bisa di-rollback). Ringkasan perubahan: {reason}\n\nIsi profil sekarang:\n{}\n\nProfil akan dipakai otomatis di semua percakapan berikutnya.",
            saved.body
        )
    } else {
        "Tidak ada perubahan pada profil (isi sama dengan sebelumnya).".to_string()
    };
    Ok(ToolOutcome {
        ok: true,
        content,
        preview: if changed { format!("Perbarui profil: {}", truncate(&reason, 40)) } else { "Profil tidak berubah".into() },
        data: Some(json!({"kind": "profile", "action": "update", "changed": changed})),
        cancelled: false,
    })
}

fn truncate(s: &str, max: usize) -> String {
    let t: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        format!("{t}…")
    } else {
        t
    }
}
