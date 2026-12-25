use rusqlite::{params, OptionalExtension};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::providers::types::{ModelDto, Protocol};

#[derive(Clone, Debug)]
pub struct ResolvedModel {
    #[allow(dead_code)]
    pub provider_id: String,
    #[allow(dead_code)]
    pub provider_name: String,
    pub protocol: Protocol,
    pub base_url: String,
    pub api_key: String,
    pub model: ModelDto,
}

/// Resolve model + kredensialnya untuk request chat (msih di backend; key tidak pernah ke UI).
pub fn resolve_model(db: &Db, model_pk: &str) -> AppResult<ResolvedModel> {
    let (provider_id, provider_name, protocol, base_url, key_enc, model) = db.with(|conn| {
        let row = conn
            .query_row(
                "SELECT p.id, p.name, p.protocol, p.base_url, p.api_key_enc,
                        m.id, m.provider_id, m.model_id, m.display_name, m.context_window, m.max_output, m.supports_vision, m.is_default
                 FROM models m JOIN providers p ON p.id = m.provider_id WHERE m.id = ?1",
                params![model_pk],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Vec<u8>>(4)?,
                        ModelDto {
                            id: r.get(5)?,
                            provider_id: r.get(6)?,
                            model_id: r.get(7)?,
                            display_name: r.get(8)?,
                            context_window: r.get::<_, i64>(9)?,
                            max_output: r.get::<_, i64>(10)?,
                            supports_vision: r.get::<_, i64>(11)? != 0,
                            is_default: r.get::<_, i64>(12)? != 0,
                        },
                    ))
                },
            )
            .optional()?;
        row.ok_or_else(|| AppError::not_found("Model tidak ditemukan. Pilih model lain di header chat."))
    })?;

    let protocol = Protocol::parse(&protocol)?;
    let api_key = crate::vault::decrypt(&key_enc)
        .map_err(|e| AppError::new("vault", format!("API key provider {provider_name} tidak bisa dibaca: {e}")))?;
    Ok(ResolvedModel {
        provider_id,
        provider_name,
        protocol,
        base_url,
        api_key,
        model,
    })
}

/// Model default global: model default dari provider yang paling awal dibuat.
pub fn first_default_model_pk(db: &Db) -> AppResult<Option<String>> {
    db.with(|conn| first_default_model_pk_conn(conn))
}

/// Versi yang menerima koneksi (dipakai di dalam `db.with` agar tidak deadlock).
pub fn first_default_model_pk_conn(conn: &rusqlite::Connection) -> AppResult<Option<String>> {
    let pk: Option<String> = conn
        .query_row(
            "SELECT m.id FROM models m JOIN providers p ON p.id = m.provider_id
             WHERE m.is_default = 1 ORDER BY p.created_at ASC, m.created_at ASC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(pk)
}
