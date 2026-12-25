use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use reqwest::StatusCode;
use serde_json::{json, Value};

use crate::error::{reqwest_message, AppError, AppResult};
use crate::providers::types::{TestInput, TestResult, Protocol};
use crate::providers::url::{chat_endpoint, models_endpoint};

pub const USER_AGENT: &str = "HomeGPT/0.1";
const TEST_TIMEOUT: Duration = Duration::from_secs(30);

pub fn http_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| AppError::new("internal", format!("Gagal menyiapkan HTTP client: {e}")))
}

pub fn auth_headers(protocol: Protocol, api_key: &str) -> AppResult<HeaderMap> {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    match protocol {
        Protocol::Openai => {
            let value = HeaderValue::from_str(&format!("Bearer {api_key}"))
                .map_err(|_| AppError::validation("API key mengandung karakter yang tidak valid."))?;
            headers.insert(AUTHORIZATION, value);
        }
        Protocol::Anthropic => {
            let value = HeaderValue::from_str(api_key)
                .map_err(|_| AppError::validation("API key mengandung karakter yang tidak valid."))?;
            headers.insert(HeaderName::from_static("x-api-key"), value);
            headers.insert(
                HeaderName::from_static("anthropic-version"),
                HeaderValue::from_static("2023-06-01"),
            );
        }
    }
    Ok(headers)
}

/// Ambil pesan error dari body JSON provider. Format OpenAI & Anthropic sama-sama
/// `{ "error": { "message": "..." } }`, tetapi sebagian provider memakai `{ "error": "..." }`.
pub fn extract_error_message(status: StatusCode, body: &str) -> AppError {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    let provider_msg = parsed.as_ref().and_then(|v| {
        let err = v.get("error")?;
        if let Some(s) = err.as_str() {
            return Some(s.to_string());
        }
        if let Some(s) = err.get("message").and_then(|m| m.as_str()) {
            return Some(s.to_string());
        }
        if let Some(s) = v.get("message").and_then(|m| m.as_str()) {
            return Some(s.to_string());
        }
        None
    });

    match status.as_u16() {
        401 | 403 => AppError::auth(format!(
            "API key ditolak ({}). {}",
            status.as_u16(),
            provider_msg.unwrap_or_else(|| "Periksa kembali API key kamu.".into())
        )),
        404 => AppError::new(
            "not_found",
            format!(
                "Endpoint tidak ditemukan (404). Periksa base URL dan ID model. {}",
                provider_msg.unwrap_or_default()
            ),
        ),
        429 => AppError::new(
            "rate_limit",
            format!(
                "Terlalu banyak permintaan atau kuota habis (429). {}",
                provider_msg.unwrap_or_default()
            ),
        ),
        s if (500..600).contains(&s) => AppError::new(
            "provider",
            format!(
                "Provider sedang bermasalah ({s}). {}",
                provider_msg.unwrap_or_default()
            ),
        ),
        _ => AppError::new(
            "provider",
            match provider_msg {
                Some(m) => format!("Provider menolak permintaan: {m}"),
                None => format!("Provider mengembalikan status {}.", status.as_u16()),
            },
        ),
    }
}

pub fn status_error(status: StatusCode, body: &str) -> AppError {
    extract_error_message(status, body)
}

/// Kirim satu request chat minimal (non-stream) untuk memastikan base URL, API key,
/// dan ID model benar-benar bisa dipakai.
pub async fn test_connection(client: &reqwest::Client, input: &TestInput, api_key: &str) -> AppResult<TestResult> {
    let protocol = Protocol::parse(&input.connection.protocol)?;
    let base = input.connection.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(AppError::validation("Base URL wajib diisi."));
    }
    if api_key.trim().is_empty() {
        return Err(AppError::validation("API key wajib diisi."));
    }
    let model_id = input.model_id.trim();
    if model_id.is_empty() {
        return Err(AppError::validation("ID model wajib diisi."));
    }
    let headers = auth_headers(protocol, api_key)?;
    let url = chat_endpoint(protocol, base);
    let max_tokens = input.max_output.unwrap_or(16).clamp(1, 64);

    let body = match protocol {
        Protocol::Openai => json!({
            "model": model_id,
            "messages": [{"role": "user", "content": "Balas: OK"}],
            "max_tokens": max_tokens,
            "stream": false,
        }),
        Protocol::Anthropic => json!({
            "model": model_id,
            "max_tokens": max_tokens,
            "messages": [{"role": "user", "content": "Balas: OK"}],
        }),
    };

    let started = Instant::now();
    let resp = client
        .post(&url)
        .headers(headers)
        .timeout(TEST_TIMEOUT)
        .json(&body)
        .send()
        .await
        .map_err(|e| request_error(e, &url))?;
    let latency_ms = started.elapsed().as_millis() as u64;

    let status = resp.status();
    let text = resp.text().await.map_err(|e| request_error(e, &url))?;
    if !status.is_success() {
        return Err(status_error(status, &text));
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| AppError::new("provider", "Provider mengembalikan respons yang bukan JSON."))?;

    let reply = match protocol {
        Protocol::Openai => value
            .pointer("/choices/0/message/content")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string(),
        Protocol::Anthropic => value
            .get("content")
            .and_then(|c| c.as_array())
            .map(|blocks| {
                blocks
                    .iter()
                    .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
                    .collect::<Vec<_>>()
                    .join("")
            })
            .unwrap_or_default(),
    };

    Ok(TestResult {
        latency_ms,
        reply: reply.trim().chars().take(80).collect(),
    })
}

/// Ambil daftar ID model dari provider. Tidak semua provider mendukung; kegagalan
/// mengembalikan pesan error yang bisa ditampilkan apa adanya.
pub async fn list_models(client: &reqwest::Client, protocol: Protocol, base_url: &str, api_key: &str) -> AppResult<Vec<String>> {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(AppError::validation("Simpan base URL provider terlebih dahulu."));
    }
    let headers = auth_headers(protocol, api_key)?;
    let url = models_endpoint(protocol, base);
    let resp = client
        .get(&url)
        .headers(headers)
        .timeout(TEST_TIMEOUT)
        .send()
        .await
        .map_err(|e| request_error(e, &url))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| request_error(e, &url))?;
    if !status.is_success() {
        return Err(status_error(status, &text));
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| AppError::new("provider", "Daftar model dari provider bukan JSON."))?;
    let arr = value
        .get("data")
        .and_then(|d| d.as_array())
        .or_else(|| value.get("models").and_then(|d| d.as_array()));
    let Some(arr) = arr else {
        return Err(AppError::new("provider", "Provider tidak mengembalikan daftar model."));
    };
    let mut ids: Vec<String> = arr
        .iter()
        .filter_map(|m| {
            m.get("id")
                .and_then(|v| v.as_str())
                .or_else(|| m.get("name").and_then(|v| v.as_str()))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .collect();
    ids.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    ids.dedup();
    if ids.is_empty() {
        return Err(AppError::new("provider", "Provider tidak mengembalikan model apa pun."));
    }
    Ok(ids)
}

fn request_error(e: reqwest::Error, url: &str) -> AppError {
    if e.is_connect() || e.is_timeout() {
        let hint = url.split('/').nth(2).unwrap_or(url);
        return AppError::network(format!(
            "{} (host: {hint})",
            reqwest_message(&e)
        ));
    }
    AppError::network(reqwest_message(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_message_openai_style() {
        let e = extract_error_message(StatusCode::UNAUTHORIZED, r#"{"error":{"message":"Incorrect API key provided"}}"#);
        assert_eq!(e.code, "auth");
        assert!(e.message.contains("Incorrect API key provided"));
    }

    #[test]
    fn error_message_anthropic_style() {
        let e = extract_error_message(
            StatusCode::NOT_FOUND,
            r#"{"type":"error","error":{"type":"not_found_error","message":"model: claude-x"}}"#,
        );
        assert_eq!(e.code, "not_found");
        assert!(e.message.contains("model: claude-x"));
    }

    #[test]
    fn error_message_string_error() {
        let e = extract_error_message(StatusCode::BAD_REQUEST, r#"{"error":"bad request xyz"}"#);
        assert_eq!(e.code, "provider");
        assert!(e.message.contains("bad request xyz"));
    }

    #[test]
    fn error_message_plain_body() {
        let e = extract_error_message(StatusCode::BAD_GATEWAY, "<html>bad gateway</html>");
        assert_eq!(e.code, "provider");
        assert!(e.message.contains("502"));
    }
}
