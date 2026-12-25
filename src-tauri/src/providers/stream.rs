//! Streaming request ke provider. Dua dialek: OpenAI-compatible & Anthropic.
//! Setiap delta diteruskan langsung ke `StreamSink`; pembatalan diperiksa per chunk.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::header::{ACCEPT, REFERER};
use reqwest::StatusCode;
use serde_json::Value;

use crate::error::{reqwest_message, AppError, AppResult};
use crate::providers::chat_types::{ChatMessage, Completion, StreamSink};
use crate::providers::dialect::{
    build_anthropic_body, build_openai_body, AnthropicAcc, AnthropicChunk, OpenAiAcc, OpenAiChunk,
    RequestOptions, ToolSpec,
};
use crate::providers::http::{auth_headers, status_error};
use crate::providers::sse::SseDecoder;
use crate::providers::types::Protocol;
use crate::providers::url::chat_endpoint;

pub struct StreamRequest<'a> {
    pub protocol: Protocol,
    pub base_url: &'a str,
    pub api_key: &'a str,
    pub model_id: &'a str,
    pub system: Option<&'a str>,
    pub messages: &'a [ChatMessage],
    pub tools: &'a [ToolSpec],
    pub max_output: i64,
}

#[allow(dead_code)]
pub const STREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
pub const STREAM_READ_TIMEOUT: Duration = Duration::from_secs(180);

pub fn cancelled(flag: &AtomicBool) -> bool {
    flag.load(Ordering::Relaxed)
}

/// Jalankan satu panggilan model streaming. `cancel` bisa di-set true dari task lain.
pub async fn stream_chat(
    client: &reqwest::Client,
    req: &StreamRequest<'_>,
    sink: &dyn StreamSink,
    cancel: &AtomicBool,
) -> AppResult<Completion> {
    match req.protocol {
        Protocol::Openai => stream_openai(client, req, sink, cancel).await,
        Protocol::Anthropic => stream_anthropic(client, req, sink, cancel).await,
    }
}

async fn stream_openai(
    client: &reqwest::Client,
    req: &StreamRequest<'_>,
    sink: &dyn StreamSink,
    cancel: &AtomicBool,
) -> AppResult<Completion> {
    let url = chat_endpoint(Protocol::Openai, req.base_url);
    let opts = RequestOptions {
        use_max_completion_tokens: crate::providers::dialect::prefers_max_completion_tokens(req.model_id),
        temperature: None,
    };
    let mut body = build_openai_body(
        req.system,
        req.model_id,
        req.messages,
        req.tools,
        req.max_output,
        true,
        &opts,
    );

    let mut resp = send_stream(client, &url, req.protocol, req.api_key, &body).await?;

    // Provider yang lebih ketat menolak `stream_options` / `reasoning_format`. Coba sekali lagi tanpa keduanya.
    if matches!(resp.status(), StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY) {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        let lower = text.to_ascii_lowercase();
        let mentions_optional = lower.contains("stream_options")
            || lower.contains("include_usage")
            || lower.contains("reasoning_format")
            || lower.contains("max_completion_tokens");
        if mentions_optional {
            if let Some(obj) = body.as_object_mut() {
                obj.remove("stream_options");
                obj.remove("reasoning_format");
                if lower.contains("max_completion_tokens") {
                    if let Some(v) = obj.remove("max_completion_tokens") {
                        obj.insert("max_tokens".into(), v);
                    }
                }
            }
            resp = send_stream(client, &url, req.protocol, req.api_key, &body).await?;
        } else {
            return Err(status_error(status, &text));
        }
    }

    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(status_error(status, &text));
    }

    let mut acc = OpenAiAcc::default();
    let mut decoder = SseDecoder::new();
    let mut cancelled_flag = false;

    'outer: while let Some(chunk) = next_chunk(&mut resp, cancel).await? {
        if cancelled(cancel) {
            cancelled_flag = true;
            break 'outer;
        }
        for ev in decoder.push(&chunk) {
            if cancelled(cancel) {
                cancelled_flag = true;
                break 'outer;
            }
            if ev.data.trim() == "[DONE]" {
                break 'outer;
            }
            let Ok(value) = serde_json::from_str::<Value>(&ev.data) else { continue };
            for out in acc.ingest(&value) {
                match out {
                    OpenAiChunk::Text(t) => sink.text(&t),
                    OpenAiChunk::Reasoning(t) => sink.reasoning(&t),
                    OpenAiChunk::Usage { input, output } => {
                        acc.input_tokens = Some(input);
                        acc.output_tokens = Some(output);
                    }
                    OpenAiChunk::Error(msg) => {
                        return Err(AppError::new("provider", format!("Provider menghentikan stream: {msg}")));
                    }
                }
            }
        }
    }

    // next_chunk mengembalikan None saat dibatalkan; tandai agar tidak dianggap selesai normal.
    if cancelled(cancel) {
        cancelled_flag = true;
    }

    for ev in decoder.finish() {
        if ev.data.trim() == "[DONE]" {
            break;
        }
        if let Ok(value) = serde_json::from_str::<Value>(&ev.data) {
            for out in acc.ingest(&value) {
                match out {
                    OpenAiChunk::Text(t) => sink.text(&t),
                    OpenAiChunk::Reasoning(t) => sink.reasoning(&t),
                    _ => {}
                }
            }
        }
    }

    let (text, reasoning, tool_calls) = acc.finalize();
    Ok(Completion {
        text,
        reasoning,
        tool_calls,
        finish_reason: acc.finish_reason.clone(),
        input_tokens: acc.input_tokens,
        output_tokens: acc.output_tokens,
        cancelled: cancelled_flag,
    })
}

async fn stream_anthropic(
    client: &reqwest::Client,
    req: &StreamRequest<'_>,
    sink: &dyn StreamSink,
    cancel: &AtomicBool,
) -> AppResult<Completion> {
    let url = chat_endpoint(Protocol::Anthropic, req.base_url);
    let mut body = build_anthropic_body(
        req.system,
        req.model_id,
        req.messages,
        req.tools,
        req.max_output,
        true,
        &RequestOptions::default(),
    );

    let mut resp = send_stream(client, &url, req.protocol, req.api_key, &body).await?;
    if matches!(resp.status(), StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY) {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        let lower = text.to_ascii_lowercase();
        if lower.contains("stream") && (lower.contains("input_schema") || lower.contains("tools")) {
            // Provider tidak mendukung tools sama sekali: coba ulang tanpa tools.
            if let Some(obj) = body.as_object_mut() {
                obj.remove("tools");
            }
            resp = send_stream(client, &url, req.protocol, req.api_key, &body).await?;
        } else {
            return Err(status_error(status, &text));
        }
    }

    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(status_error(status, &text));
    }

    let mut acc = AnthropicAcc::default();
    let mut decoder = SseDecoder::new();
    let mut cancelled_flag = false;

    'outer: while let Some(chunk) = next_chunk(&mut resp, cancel).await? {
        if cancelled(cancel) {
            cancelled_flag = true;
            break 'outer;
        }
        for ev in decoder.push(&chunk) {
            if cancelled(cancel) {
                cancelled_flag = true;
                break 'outer;
            }
            let Ok(value) = serde_json::from_str::<Value>(&ev.data) else { continue };
            for out in acc.ingest(&value) {
                match out {
                    AnthropicChunk::Text(t) => sink.text(&t),
                    AnthropicChunk::Reasoning(t) => sink.reasoning(&t),
                    AnthropicChunk::Done => break 'outer,
                    AnthropicChunk::Error(msg) => {
                        return Err(AppError::new("provider", format!("Provider menghentikan stream: {msg}")));
                    }
                }
            }
        }
    }

    // Bila loop berhenti karena next_chunk mengembalikan None akibat pembatalan.
    if cancelled(cancel) {
        cancelled_flag = true;
    }

    let (text, reasoning, tool_calls) = acc.finalize();
    Ok(Completion {
        text,
        reasoning,
        tool_calls,
        finish_reason: acc.finish_reason.clone(),
        input_tokens: acc.input_tokens,
        output_tokens: acc.output_tokens,
        cancelled: cancelled_flag,
    })
}

async fn send_stream(
    client: &reqwest::Client,
    url: &str,
    protocol: Protocol,
    api_key: &str,
    body: &Value,
) -> AppResult<reqwest::Response> {
    let mut headers = auth_headers(protocol, api_key)?;
    headers.insert(ACCEPT, "text/event-stream".parse().unwrap());
    // OpenRouter memakai header ini untuk labeling; server lain mengabaikannya.
    headers.insert(REFERER, "https://github.com/IsraaDeveloper/Home-GPT".parse().unwrap());
    client
        .post(url)
        .headers(headers)
        .timeout(STREAM_READ_TIMEOUT)
        .json(body)
        .send()
        .await
        .map_err(|e| {
            if e.is_connect() || e.is_timeout() {
                AppError::network(format!(
                    "{} (host: {})",
                    reqwest_message(&e),
                    url.split('/').nth(2).unwrap_or(url)
                ))
            } else {
                AppError::network(reqwest_message(&e))
            }
        })
}

/// Ambil potongan berikutnya dari body response. Mengembalikan None di akhir stream.
pub(crate) async fn next_chunk(resp: &mut reqwest::Response, cancel: &AtomicBool) -> AppResult<Option<String>> {
    loop {
        if cancelled(cancel) {
            return Ok(None);
        }
        let next: Result<Result<Option<bytes::Bytes>, reqwest::Error>, tokio::time::error::Elapsed> =
            tokio::time::timeout(Duration::from_millis(500), resp.chunk()).await;
        match next {
            Ok(Ok(Some(bytes))) => return Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
            Ok(Ok(None)) => return Ok(None),
            Ok(Err(e)) => return Err(AppError::network(format!("Stream terputus: {}", reqwest_message(&e)))),
            Err(_) => continue, // timeout pendek hanya untuk memeriksa flag pembatalan
        }
    }
}

#[allow(dead_code)]
fn _unused(_: fn(&str) -> Value) {}
