//! Tes streaming end-to-end terhadap server SSE lokal (tanpa jaringan luar).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use crate::providers::chat_types::{ChatMessage, StreamSink};
use crate::providers::stream::{stream_chat, StreamRequest};
use crate::providers::types::Protocol;

struct CollectSink {
    text: Mutex<String>,
    reasoning: Mutex<String>,
}

impl StreamSink for CollectSink {
    fn text(&self, delta: &str) {
        self.text.lock().unwrap().push_str(delta);
    }
    fn reasoning(&self, delta: &str) {
        self.reasoning.lock().unwrap().push_str(delta);
    }
}

/// Server SSE tiruan yang mengirim daftar chunk dengan jeda kecil, lalu menutup koneksi.
async fn serve_sse(chunks: Vec<String>, delay_ms: u64, status: u16) -> (String, tokio::task::JoinHandle<()>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 8192];
        let _ = socket.read(&mut buf).await;
        let head = format!(
            "HTTP/1.1 {status} X\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n"
        );
        let _ = socket.write_all(head.as_bytes()).await;
        for c in chunks {
            let _ = socket.write_all(c.as_bytes()).await;
            let _ = socket.flush().await;
            if delay_ms > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            }
        }
        // Tunggu client menutup koneksi (atau 5 detik) supaya stream benar-benar menggantung
        // seperti server yang masih "berpikir". Tanpa ini socket ditutup dan EOF datang sebelum cancel.
        let mut buf = [0u8; 64];
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            tokio::io::AsyncReadExt::read(&mut socket, &mut buf),
        )
        .await;
        let _ = socket.shutdown().await;
    });
    (format!("http://{addr}"), handle)
}

fn sse(data: &str) -> String {
    format!("data: {data}\n\n")
}

#[test]
fn openai_stream_end_to_end_with_reasoning_tools_and_usage() {
    let chunks = vec![
        sse(r#"{"choices":[{"delta":{"reasoning_content":"mikir"}}]}"#),
        sse(r#"{"choices":[{"delta":{"content":"Halo "}}]}"#),
        sse(r#"{"choices":[{"delta":{"content":"dunia"}}]}"#),
        sse(r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_9","function":{"name":"list_dir","arguments":"{\"path\":\".\"}"}}]}}]}"#),
        sse(r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#),
        sse(r#"{"choices":[],"usage":{"prompt_tokens":21,"completion_tokens":5}}"#),
        "data: [DONE]\n\n".to_string(),
    ];
    let (base, server) = tauri::async_runtime::block_on(serve_sse(chunks, 1, 200));

    let sink = CollectSink { text: Mutex::new(String::new()), reasoning: Mutex::new(String::new()) };
    let cancel = AtomicBool::new(false);
    let messages = vec![ChatMessage::user("hai")];
    let req = StreamRequest {
        protocol: Protocol::Openai,
        base_url: &base,
        api_key: "sk-test",
        model_id: "mock-gpt-4o",
        system: Some("sys"),
        messages: &messages,
        tools: &[],
        max_output: 512,
    };
    let client = reqwest::Client::new();
    let c = tauri::async_runtime::block_on(stream_chat(&client, &req, &sink, &cancel)).expect("stream ok");
    assert_eq!(c.text, "Halo dunia");
    assert_eq!(sink.text.lock().unwrap().as_str(), "Halo dunia");
    assert_eq!(c.reasoning, "mikir");
    assert_eq!(c.tool_calls.len(), 1);
    assert_eq!(c.tool_calls[0].name, "list_dir");
    assert_eq!(c.tool_calls[0].arguments, "{\"path\":\".\"}");
    assert_eq!(c.finish_reason.as_deref(), Some("tool_calls"));
    assert_eq!(c.input_tokens, Some(21));
    assert_eq!(c.output_tokens, Some(5));
    assert!(!c.cancelled);
    server.abort();
}

#[test]
fn anthropic_stream_end_to_end() {
    let chunks = vec![
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":30,\"output_tokens\":1}}}\n\n".to_string(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n".to_string(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"rencana\"}}\n\n".to_string(),
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n".to_string(),
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"**Siap**\"}}\n\n".to_string(),
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":9}}\n\n".to_string(),
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_string(),
    ];
    let (base, server) = tauri::async_runtime::block_on(serve_sse(chunks, 1, 200));
    let sink = CollectSink { text: Mutex::new(String::new()), reasoning: Mutex::new(String::new()) };
    let cancel = AtomicBool::new(false);
    let messages = vec![ChatMessage::user("hai")];
    let req = StreamRequest {
        protocol: Protocol::Anthropic,
        base_url: &base,
        api_key: "sk-ant-test",
        model_id: "claude-x",
        system: Some("sys"),
        messages: &messages,
        tools: &[],
        max_output: 512,
    };
    let client = reqwest::Client::new();
    let c = tauri::async_runtime::block_on(stream_chat(&client, &req, &sink, &cancel)).expect("stream ok");
    assert_eq!(c.text, "**Siap**");
    assert_eq!(c.reasoning, "rencana");
    assert_eq!(c.finish_reason.as_deref(), Some("end_turn"));
    assert_eq!(c.input_tokens, Some(30));
    assert_eq!(c.output_tokens, Some(9));
    server.abort();
}

#[test]
fn cancel_stops_stream_promptly_and_keeps_partial() {
    // Server mengirim chunk lalu diam lama; pembatalan harus menghentikan tanpa menunggu selesai.
    let chunks = vec![sse(r#"{"choices":[{"delta":{"content":"awal"}}]}"#)];
    let (base, server) = tauri::async_runtime::block_on(serve_sse(chunks, 0, 200));
    // Tidak menutup koneksi: biarkan server menggantung dengan task terpisah.
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel2 = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        cancel2.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let sink = CollectSink { text: Mutex::new(String::new()), reasoning: Mutex::new(String::new()) };
    let messages = vec![ChatMessage::user("hai")];
    let req = StreamRequest {
        protocol: Protocol::Openai,
        base_url: &base,
        api_key: "sk-test",
        model_id: "m",
        system: None,
        messages: &messages,
        tools: &[],
        max_output: 64,
    };
    let client = reqwest::Client::new();
    let t0 = std::time::Instant::now();
    let c = tauri::async_runtime::block_on(stream_chat(&client, &req, &sink, &cancel)).expect("stream ok");
    assert!(t0.elapsed().as_millis() < 2000, "cancel harus cepat, bukan menunggu read timeout");
    assert!(c.cancelled);
    assert_eq!(c.text, "awal");
    server.abort();
}

#[test]
fn http_error_is_mapped_to_indonesian_message() {
    let body = r#"{"error":{"message":"Incorrect API key provided"}}"#;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        let (mut socket, _) = listener.accept().unwrap();
        let mut buf = [0u8; 8192];
        let _ = socket.read(&mut buf);
        let resp = format!("HTTP/1.1 401 Unauthorized\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
        let _ = socket.write_all(resp.as_bytes());
    });
    let base = format!("http://{addr}");
    let sink = CollectSink { text: Mutex::new(String::new()), reasoning: Mutex::new(String::new()) };
    let cancel = AtomicBool::new(false);
    let messages = vec![ChatMessage::user("hai")];
    let req = StreamRequest {
        protocol: Protocol::Openai,
        base_url: &base,
        api_key: "sk-salah",
        model_id: "m",
        system: None,
        messages: &messages,
        tools: &[],
        max_output: 64,
    };
    let client = reqwest::Client::new();
    let err = tauri::async_runtime::block_on(stream_chat(&client, &req, &sink, &cancel)).unwrap_err();
    assert_eq!(err.code, "auth");
    assert!(err.message.contains("Incorrect API key provided"), "{}", err.message);
}
