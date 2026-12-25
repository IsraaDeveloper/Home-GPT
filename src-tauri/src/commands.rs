use std::path::PathBuf;
use std::sync::Mutex;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::providers::http::{http_client, list_models, test_connection};
use crate::providers::store::{delete_provider, list_providers, provider_api_key, save_provider, set_default_model};
use crate::providers::types::{ConnectionInput, Protocol, ProviderDto, ProviderInput, TestInput, TestResult};
use crate::providers::url::normalize_base_url;

/// Cache HTTP client yang dibuat sekali (connection pool dipakai ulang).
#[derive(Default)]
pub struct HttpState(pub Mutex<Option<reqwest::Client>>);

impl HttpState {
    pub fn client(&self) -> AppResult<reqwest::Client> {
        let mut guard = self
            .0
            .lock()
            .map_err(|_| AppError::new("internal", "HTTP state tidak tersedia"))?;
        if let Some(c) = guard.as_ref() {
            return Ok(c.clone());
        }
        let c = http_client()?;
        *guard = Some(c.clone());
        Ok(c)
    }
}

/// Kumpulkan (protokol, base URL, API key) dari input form.
/// API key boleh kosong jika `providerId` menunjuk provider tersimpan (pakai key lama).
fn resolve_connection(db: &Db, conn: &ConnectionInput) -> AppResult<(Protocol, String, String)> {
    let protocol = Protocol::parse(&conn.protocol)?;
    let base_url = normalize_base_url(protocol, &conn.base_url)?;
    let api_key = match conn.api_key.as_deref().map(str::trim) {
        Some(key) if !key.is_empty() => key.to_string(),
        _ => match conn.provider_id.as_deref() {
            Some(pid) => provider_api_key(db, pid)?,
            None => return Err(AppError::validation("API key wajib diisi.")),
        },
    };
    Ok((protocol, base_url, api_key))
}

#[tauri::command]
pub async fn providers_list(db: tauri::State<'_, Db>) -> AppResult<Vec<ProviderDto>> {
    list_providers(&db)
}

#[tauri::command]
pub async fn providers_save(db: tauri::State<'_, Db>, input: ProviderInput) -> AppResult<ProviderDto> {
    save_provider(&db, input)
}

#[tauri::command]
pub async fn providers_delete(db: tauri::State<'_, Db>, id: String) -> AppResult<()> {
    delete_provider(&db, &id)
}

#[tauri::command]
pub async fn models_set_default(db: tauri::State<'_, Db>, id: String) -> AppResult<()> {
    set_default_model(&db, &id)
}

#[tauri::command]
pub async fn providers_test(
    db: tauri::State<'_, Db>,
    http: tauri::State<'_, HttpState>,
    input: TestInput,
) -> AppResult<TestResult> {
    let client = http.client()?;
    let (protocol, base_url, api_key) = resolve_connection(&db, &input.connection)?;
    let model_id = input.model_id.trim().to_string();
    if model_id.is_empty() {
        return Err(AppError::validation("Isi ID model terlebih dahulu sebelum tes koneksi."));
    }
    let normalized = TestInput {
        connection: ConnectionInput {
            provider_id: None,
            protocol: protocol.as_str().to_string(),
            base_url,
            api_key: None,
        },
        model_id,
        max_output: input.max_output,
    };
    test_connection(&client, &normalized, &api_key).await
}

#[tauri::command]
pub async fn providers_list_models(
    db: tauri::State<'_, Db>,
    http: tauri::State<'_, HttpState>,
    input: ConnectionInput,
) -> AppResult<Vec<String>> {
    let client = http.client()?;
    let (protocol, base_url, api_key) = resolve_connection(&db, &input)?;
    list_models(&client, protocol, &base_url, &api_key).await
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub provider_count: usize,
    pub has_provider: bool,
    pub model_count: usize,
    pub default_model_id: Option<String>,
}

/// Ringkasan provider; dipakai UI untuk memutuskan onboarding atau halaman chat.
#[tauri::command]
pub async fn providers_status(db: tauri::State<'_, Db>) -> AppResult<ProviderStatus> {
    let providers = list_providers(&db)?;
    let model_count = providers.iter().map(|p| p.models.len()).sum();
    let default_model_id = providers
        .iter()
        .flat_map(|p| p.models.iter())
        .find(|m| m.is_default)
        .map(|m| m.id.clone());
    Ok(ProviderStatus {
        provider_count: providers.len(),
        has_provider: !providers.is_empty(),
        model_count,
        default_model_id,
    })
}

#[tauri::command]
pub async fn settings_get(db: tauri::State<'_, Db>, key: String) -> AppResult<Option<String>> {
    db.with(|conn| {
        let value = conn
            .query_row("SELECT value FROM settings WHERE key = ?1", rusqlite::params![key], |r| r.get(0))
            .optional()?;
        Ok(value)
    })
}

#[tauri::command]
pub async fn settings_set(db: tauri::State<'_, Db>, key: String, value: String) -> AppResult<()> {
    if key.len() > 80 || value.len() > 100_000 {
        return Err(AppError::validation("Pengaturan terlalu besar untuk disimpan."));
    }
    db.with(|conn| {
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, value],
        )?;
        Ok(())
    })
}

/// Path folder default untuk folder kerja tool (dipakai di onboarding, aktif penuh di M3).
#[tauri::command]
pub async fn default_work_dir() -> AppResult<Option<String>> {
    Ok(default_work_dir_path().map(|p| p.to_string_lossy().to_string()))
}

pub fn default_work_dir_path() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    for candidate in [
        home.join("Projects"),
        home.join("Project"),
        home.join("Documents"),
        home.join("Desktop"),
    ] {
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    Some(home)
}
