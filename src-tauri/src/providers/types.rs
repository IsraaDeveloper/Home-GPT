use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Openai,
    Anthropic,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::Openai => "openai",
            Protocol::Anthropic => "anthropic",
        }
    }

    pub fn parse(raw: &str) -> AppResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "openai" => Ok(Protocol::Openai),
            "anthropic" => Ok(Protocol::Anthropic),
            other => Err(AppError::validation(format!("Format provider tidak dikenal: {other}"))),
        }
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModelDto {
    pub id: String,
    pub provider_id: String,
    pub model_id: String,
    pub display_name: String,
    pub context_window: i64,
    pub max_output: i64,
    pub supports_vision: bool,
    pub is_default: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProviderDto {
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    pub base_url: String,
    /// 4 karakter terakhir API key untuk ditampilkan; API key penuh tidak pernah dikirim ke UI.
    pub api_key_hint: Option<String>,
    pub has_api_key: bool,
    pub models: Vec<ModelDto>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModelInput {
    pub id: Option<String>,
    pub model_id: String,
    pub display_name: Option<String>,
    pub context_window: i64,
    pub max_output: i64,
    pub supports_vision: Option<bool>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInput {
    pub id: Option<String>,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    /// Kosong / tidak ada saat update berarti pakai API key yang sudah tersimpan.
    pub api_key: Option<String>,
    pub models: Vec<ModelInput>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInput {
    pub provider_id: Option<String>,
    pub protocol: String,
    pub base_url: String,
    pub api_key: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TestInput {
    #[serde(flatten)]
    pub connection: ConnectionInput,
    pub model_id: String,
    pub max_output: Option<i64>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub latency_ms: u64,
    pub reply: String,
}

pub fn validate_model(m: &ModelInput) -> AppResult<()> {
    let model_id = m.model_id.trim();
    if model_id.is_empty() {
        return Err(AppError::validation("ID model wajib diisi."));
    }
    if model_id.chars().count() > 200 {
        return Err(AppError::validation("ID model terlalu panjang."));
    }
    if m.context_window < 1_000 {
        return Err(AppError::validation(
            "Context window minimal 1.000 token. Periksa kembali angkanya.",
        ));
    }
    if m.context_window > 20_000_000 {
        return Err(AppError::validation("Context window terlalu besar (maksimal 20.000.000)."));
    }
    if m.max_output < 1 {
        return Err(AppError::validation("Max output token minimal 1."));
    }
    if m.max_output > m.context_window {
        return Err(AppError::validation(
            "Max output token tidak boleh melebihi context window.",
        ));
    }
    Ok(())
}

pub fn validate_provider(input: &ProviderInput) -> AppResult<Protocol> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::validation("Nama provider wajib diisi."));
    }
    if name.chars().count() > 60 {
        return Err(AppError::validation("Nama provider maksimal 60 karakter."));
    }
    let protocol = Protocol::parse(&input.protocol)?;
    if input.models.is_empty() {
        return Err(AppError::validation("Tambahkan minimal satu model."));
    }
    for m in &input.models {
        validate_model(m)?;
    }
    // Duplikat ID model dalam satu provider
    for (i, a) in input.models.iter().enumerate() {
        for b in input.models.iter().skip(i + 1) {
            if a.model_id.trim() == b.model_id.trim() {
                return Err(AppError::validation(format!(
                    "Model \"{}\" tercantum lebih dari sekali.",
                    a.model_id.trim()
                )));
            }
        }
    }
    Ok(protocol)
}
