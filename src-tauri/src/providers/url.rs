use url::Url;

use crate::error::{AppError, AppResult};
use crate::providers::types::Protocol;

/// Menormalkan base URL yang diketik user sehingga konsisten disimpan.
/// - Menambah `https://` bila skema tidak ditulis.
/// - Membuang garis miring di akhir.
/// - Menghapus suffix endpoint yang tidak sengaja ikut ditempel
///   (`/chat/completions`, `/messages`, `/models`, `/v1` untuk Anthropic).
pub fn normalize_base_url(protocol: Protocol, raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("Base URL wajib diisi."));
    }
    if trimmed.chars().any(|c| c.is_whitespace()) {
        return Err(AppError::validation("Base URL tidak boleh mengandung spasi."));
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let mut url = Url::parse(&with_scheme)
        .map_err(|_| AppError::validation("Base URL tidak valid. Contoh: https://api.openai.com/v1"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::validation("Base URL harus memakai http atau https."));
    }
    if url.host_str().is_none() {
        return Err(AppError::validation("Base URL tidak memiliki host."));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(AppError::validation("Base URL tidak boleh berisi query atau fragmen."));
    }
    url.set_query(None);
    url.set_fragment(None);

    let mut path = url.path().trim_end_matches('/').to_string();
    match protocol {
        Protocol::Openai => {
            for suffix in ["/chat/completions", "/completions", "/models"] {
                if let Some(stripped) = path.strip_suffix(suffix) {
                    path = stripped.trim_end_matches('/').to_string();
                    break;
                }
            }
        }
        Protocol::Anthropic => {
            for suffix in ["/v1/messages", "/messages"] {
                if let Some(stripped) = path.strip_suffix(suffix) {
                    path = stripped.trim_end_matches('/').to_string();
                    break;
                }
            }
            if let Some(stripped) = path.strip_suffix("/v1") {
                path = stripped.to_string();
            }
        }
    }
    url.set_path(&path);
    Ok(url.as_str().trim_end_matches('/').to_string())
}

pub fn chat_endpoint(protocol: Protocol, base: &str) -> String {
    match protocol {
        Protocol::Openai => format!("{base}/chat/completions"),
        Protocol::Anthropic => format!("{base}/v1/messages"),
    }
}

pub fn models_endpoint(protocol: Protocol, base: &str) -> String {
    match protocol {
        Protocol::Openai => format!("{base}/models"),
        Protocol::Anthropic => format!("{base}/v1/models?limit=1000"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_keeps_v1() {
        let u = normalize_base_url(Protocol::Openai, "https://api.openai.com/v1/").unwrap();
        assert_eq!(u, "https://api.openai.com/v1");
        assert_eq!(chat_endpoint(Protocol::Openai, &u), "https://api.openai.com/v1/chat/completions");
    }

    #[test]
    fn openai_strips_full_endpoint() {
        let u = normalize_base_url(Protocol::Openai, "https://openrouter.ai/api/v1/chat/completions").unwrap();
        assert_eq!(u, "https://openrouter.ai/api/v1");
    }

    #[test]
    fn openai_adds_scheme() {
        let u = normalize_base_url(Protocol::Openai, "localhost:11434/v1").unwrap();
        assert_eq!(u, "https://localhost:11434/v1");
    }

    #[test]
    fn anthropic_strips_v1_and_messages() {
        let u = normalize_base_url(Protocol::Anthropic, "https://api.anthropic.com/v1/messages").unwrap();
        assert_eq!(u, "https://api.anthropic.com");
        let u2 = normalize_base_url(Protocol::Anthropic, "https://api.anthropic.com/v1").unwrap();
        assert_eq!(u2, "https://api.anthropic.com");
        assert_eq!(chat_endpoint(Protocol::Anthropic, &u2), "https://api.anthropic.com/v1/messages");
    }

    #[test]
    fn anthropic_keeps_proxy_prefix() {
        let u = normalize_base_url(Protocol::Anthropic, "https://proxy.example.com/anthropic/v1/").unwrap();
        assert_eq!(u, "https://proxy.example.com/anthropic");
        assert_eq!(chat_endpoint(Protocol::Anthropic, &u), "https://proxy.example.com/anthropic/v1/messages");
    }

    #[test]
    fn rejects_bad_input() {
        assert!(normalize_base_url(Protocol::Openai, "").is_err());
        assert!(normalize_base_url(Protocol::Openai, "ftp://x.com").is_err());
        assert!(normalize_base_url(Protocol::Openai, "https://x.com/?a=1").is_err());
    }
}
