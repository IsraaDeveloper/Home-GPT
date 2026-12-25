use rusqlite::{params, OptionalExtension};

use crate::db::{now_iso, Db};
use crate::error::{AppError, AppResult};
use crate::providers::types::{ModelDto, Protocol, ProviderDto, ProviderInput};
use crate::providers::url::normalize_base_url;
use crate::providers::types::validate_provider;
use crate::vault;

pub fn list_providers(db: &Db) -> AppResult<Vec<ProviderDto>> {
    db.with(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, name, protocol, base_url, api_key_enc, created_at, updated_at
             FROM providers ORDER BY created_at ASC, name COLLATE NOCASE ASC",
        )?;
        let rows: Vec<(String, String, String, String, Vec<u8>, String, String)> = stmt
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut out = Vec::with_capacity(rows.len());
        for (id, name, protocol, base_url, key_enc, created_at, updated_at) in rows {
            let models = list_models_for(conn, &id)?;
            out.push(ProviderDto {
                id,
                name,
                protocol: Protocol::parse(&protocol)?,
                base_url,
                api_key_hint: hint_from_enc(&key_enc),
                has_api_key: !key_enc.is_empty(),
                models,
                created_at,
                updated_at,
            });
        }
        Ok(out)
    })
}

fn hint_from_enc(enc: &[u8]) -> Option<String> {
    let key = vault::decrypt(enc).ok()?;
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let count = trimmed.chars().count();
    if count <= 4 {
        return Some("••••".into());
    }
    let tail: String = trimmed.chars().skip(count - 4).collect();
    Some(format!("••••{tail}"))
}

fn list_models_for(conn: &rusqlite::Connection, provider_id: &str) -> AppResult<Vec<ModelDto>> {
    let mut stmt = conn.prepare(
        "SELECT id, provider_id, model_id, display_name, context_window, max_output, supports_vision, is_default
         FROM models WHERE provider_id = ?1 ORDER BY created_at ASC, model_id COLLATE NOCASE ASC",
    )?;
    let rows = stmt
        .query_map(params![provider_id], |r| {
            Ok(ModelDto {
                id: r.get(0)?,
                provider_id: r.get(1)?,
                model_id: r.get(2)?,
                display_name: r.get(3)?,
                context_window: r.get(4)?,
                max_output: r.get(5)?,
                supports_vision: r.get::<_, i64>(6)? != 0,
                is_default: r.get::<_, i64>(7)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get_provider(db: &Db, id: &str) -> AppResult<ProviderDto> {
    list_providers(db)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| AppError::not_found("Provider tidak ditemukan."))
}

/// API key tersimpan (terdekripsi). Hanya dipakai di backend untuk request HTTP.
pub fn provider_api_key(db: &Db, id: &str) -> AppResult<String> {
    let enc: Option<Vec<u8>> = db.with(|conn| {
        let row = conn
            .query_row("SELECT api_key_enc FROM providers WHERE id = ?1", params![id], |r| {
                r.get::<_, Vec<u8>>(0)
            })
            .optional()?;
        Ok(row)
    })?;
    let enc = enc.ok_or_else(|| AppError::not_found("Provider tidak ditemukan."))?;
    vault::decrypt(&enc).map_err(|e| AppError::new("vault", e))
}

/// Simpan provider baru atau ubah yang sudah ada (beserta daftar modelnya).
/// Jika `input.api_key` kosong saat update, API key lama dipertahankan.
pub fn save_provider(db: &Db, input: ProviderInput) -> AppResult<ProviderDto> {
    let protocol = validate_provider(&input)?;
    let base_url = normalize_base_url(protocol, &input.base_url)?;
    let name = input.name.trim().to_string();
    let now = now_iso();

    let api_key_plain = input.api_key.as_ref().map(|k| k.trim().to_string()).filter(|k| !k.is_empty());

    let enc_new = match (&api_key_plain, &input.id) {
        (Some(key), _) => Some(vault::encrypt(key).map_err(|e| AppError::new("vault", e))?),
        (None, None) => {
            return Err(AppError::validation("API key wajib diisi."));
        }
        (None, Some(_)) => None,
    };

    let provider_id: String = db.with(|conn| -> AppResult<String> {
        let id = match &input.id {
            Some(existing) => {
                let found: Option<String> = conn
                    .query_row("SELECT id FROM providers WHERE id = ?1", params![existing], |r| r.get(0))
                    .optional()?;
                let id = found.ok_or_else(|| AppError::not_found("Provider tidak ditemukan."))?;
                match &enc_new {
                    Some(enc) => conn.execute(
                        "UPDATE providers SET name=?1, protocol=?2, base_url=?3, api_key_enc=?4, updated_at=?5 WHERE id=?6",
                        params![name, protocol.as_str(), base_url, enc, now, id],
                    )?,
                    None => conn.execute(
                        "UPDATE providers SET name=?1, protocol=?2, base_url=?3, updated_at=?4 WHERE id=?5",
                        params![name, protocol.as_str(), base_url, now, id],
                    )?,
                };
                id
            }
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                let enc = enc_new.as_ref().expect("API key baru wajib ada");
                conn.execute(
                    "INSERT INTO providers (id, name, protocol, base_url, api_key_enc, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                    params![id, name, protocol.as_str(), base_url, enc, now],
                )?;
                id
            }
        };

        conn.execute_batch("BEGIN;")?;
        let result = (|| -> AppResult<()> {
            // Model yang tidak ada lagi di input dihapus.
            let keep_ids: Vec<String> = input
                .models
                .iter()
                .filter_map(|m| m.id.clone())
                .collect();
            let existing: Vec<String> = {
                let mut stmt = conn.prepare("SELECT id FROM models WHERE provider_id = ?1")?;
                let ids = stmt
                    .query_map(params![id], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                ids
            };
            for old in existing {
                if !keep_ids.contains(&old) {
                    conn.execute("DELETE FROM models WHERE id = ?1 AND provider_id = ?2", params![old, id])?;
                }
            }

            let has_default: i64 = conn.query_row(
                "SELECT COUNT(*) FROM models WHERE provider_id = ?1 AND is_default = 1",
                params![id],
                |r| r.get(0),
            )?;

            for (idx, m) in input.models.iter().enumerate() {
                let model_pk = m.id.clone().unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                let model_id = m.model_id.trim().to_string();
                let display_name = m
                    .display_name
                    .as_ref()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| model_id.clone());
                let vision = m.supports_vision.unwrap_or(false) as i64;
                let make_default = idx == 0 && has_default == 0;

                let exists: Option<String> = conn
                    .query_row(
                        "SELECT id FROM models WHERE id = ?1 AND provider_id = ?2",
                        params![model_pk, id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if exists.is_some() {
                    conn.execute(
                        "UPDATE models SET model_id=?1, display_name=?2, context_window=?3, max_output=?4, supports_vision=?5 WHERE id=?6",
                        params![model_id, display_name, m.context_window, m.max_output, vision, model_pk],
                    )?;
                } else {
                    conn.execute(
                        "INSERT INTO models (id, provider_id, model_id, display_name, context_window, max_output, supports_vision, is_default, created_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                        params![model_pk, id, model_id, display_name, m.context_window, m.max_output, vision, make_default as i64, now],
                    )?;
                }
            }

            // Pastikan selalu ada satu model default per provider.
            let still_default: i64 = conn.query_row(
                "SELECT COUNT(*) FROM models WHERE provider_id = ?1 AND is_default = 1",
                params![id],
                |r| r.get(0),
            )?;
            if still_default == 0 {
                let _ = conn.execute(
                    "UPDATE models SET is_default = 1 WHERE id = (
                        SELECT id FROM models WHERE provider_id = ?1 ORDER BY created_at ASC, model_id ASC LIMIT 1
                     )",
                    params![id],
                )?;
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                conn.execute_batch("COMMIT;")?;
                Ok(id)
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    })?;

    get_provider(db, &provider_id)
}

pub fn delete_provider(db: &Db, id: &str) -> AppResult<()> {
    db.with(|conn| {
        let affected = conn.execute("DELETE FROM providers WHERE id = ?1", params![id])?;
        if affected == 0 {
            return Err(AppError::not_found("Provider tidak ditemukan."));
        }
        Ok(())
    })
}

pub fn set_default_model(db: &Db, model_pk: &str) -> AppResult<()> {
    db.with(|conn| {
        let provider_id: Option<String> = conn
            .query_row("SELECT provider_id FROM models WHERE id = ?1", params![model_pk], |r| r.get(0))
            .optional()?;
        let Some(provider_id) = provider_id else {
            return Err(AppError::not_found("Model tidak ditemukan."));
        };
        conn.execute_batch("BEGIN;")?;
        conn.execute("UPDATE models SET is_default = 0 WHERE provider_id = ?1", params![provider_id])?;
        conn.execute("UPDATE models SET is_default = 1 WHERE id = ?1", params![model_pk])?;
        conn.execute_batch("COMMIT;")?;
        Ok(())
    })
}
