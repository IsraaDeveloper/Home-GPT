//! Dialek provider: perbedaan format pesan, tool, dan opsi antar OpenAI-compatible & Anthropic.

use serde_json::{json, Value};

use crate::providers::chat_types::{ChatMessage, ToolCall};

#[cfg(test)]
#[derive(Clone, Debug, PartialEq)]
pub enum Dialect {
    Openai,
    Anthropic,
}

/// Definisi tool yang netral (JSON Schema), dipetakan per dialek.
#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

/// Opsi yang memengaruhi bentuk request.
#[derive(Clone, Debug, Default)]
pub struct RequestOptions {
    /// Model reasoning OpenAI (o-series, gpt-5 ke atas) menolak `max_tokens`; pakai `max_completion_tokens`.
    pub use_max_completion_tokens: bool,
    #[allow(dead_code)]
    pub temperature: Option<f32>,
}

/// Aturan nama model yang memakai `max_completion_tokens`.
pub fn prefers_max_completion_tokens(model_id: &str) -> bool {
    let m = model_id.to_ascii_lowercase();
    m.starts_with("o1")
        || m.starts_with("o3")
        || m.starts_with("o4")
        || m.starts_with("gpt-5")
        || m.contains("/o1")
        || m.contains("/o3")
        || m.contains("/o4")
        || m.contains("/gpt-5")
}

pub fn build_openai_body(
    system: Option<&str>,
    model: &str,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
    max_output: i64,
    stream: bool,
    opts: &RequestOptions,
) -> Value {
    let mut msgs: Vec<Value> = Vec::new();
    if let Some(s) = system {
        msgs.push(json!({"role": "system", "content": s}));
    }
    for m in messages {
        match m.role.as_str() {
            "user" => msgs.push(json!({"role": "user", "content": m.content})),
            "assistant" => {
                let mut obj = json!({"role": "assistant", "content": if m.content.is_empty() { Value::Null } else { Value::String(m.content.clone()) }});
                if !m.tool_calls.is_empty() {
                    obj["tool_calls"] = Value::Array(
                        m.tool_calls
                            .iter()
                            .map(|t| {
                                json!({
                                    "id": t.id,
                                    "type": "function",
                                    "function": { "name": t.name, "arguments": t.arguments }
                                })
                            })
                            .collect(),
                    );
                }
                msgs.push(obj);
            }
            "tool" => msgs.push(json!({
                "role": "tool",
                "tool_call_id": m.tool_call_id,
                "content": m.content,
            })),
            _ => {}
        }
    }

    let mut body = json!({
        "model": model,
        "messages": msgs,
        "stream": stream,
    });

    if opts.use_max_completion_tokens {
        body["max_completion_tokens"] = json!(max_output);
    } else {
        body["max_tokens"] = json!(max_output);
    }
    if let Some(t) = opts.temperature {
        body["temperature"] = json!(t);
    }
    if stream {
        // Sebagian provider menolak field ini; fallback dilakukan di pemanggil bila 400.
        body["stream_options"] = json!({"include_usage": true});
        // Sebagian server (vLLM, llama.cpp) memakai nama ini untuk reasoning terpisah.
        body["reasoning_format"] = json!("auto");
    }

    if !tools.is_empty() {
        body["tools"] = Value::Array(
            tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.parameters,
                        }
                    })
                })
                .collect(),
        );
    }
    body
}

pub fn build_anthropic_body(
    system: Option<&str>,
    model: &str,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
    max_output: i64,
    stream: bool,
    opts: &RequestOptions,
) -> Value {
    // Anthropic: pesan system terpisah; tool result masuk ke content user dengan tipe tool_result.
    // Berturut-turut pesan dengan role sama digabung.
    let mut out: Vec<Value> = Vec::new();
    let mut pending_tool_results: Vec<Value> = Vec::new();

    fn push_block(out: &mut Vec<Value>, role: &str, block: Value) {
        if let Some(last) = out.last_mut() {
            if last["role"] == role {
                last["content"].as_array_mut().unwrap().push(block);
                return;
            }
        }
        out.push(json!({"role": role, "content": [block]}));
    }

    let flush_tools = |out: &mut Vec<Value>, pending: &mut Vec<Value>| {
        if !pending.is_empty() {
            let blocks = std::mem::take(pending);
            for block in blocks {
                push_block(out, "user", block);
            }
        }
    };

    for m in messages {
        match m.role.as_str() {
            "user" => {
                flush_tools(&mut out, &mut pending_tool_results);
                if !m.content.is_empty() {
                    push_block(&mut out, "user", json!({"type": "text", "text": m.content}));
                }
            }
            "assistant" => {
                flush_tools(&mut out, &mut pending_tool_results);
                let mut content: Vec<Value> = Vec::new();
                if !m.content.is_empty() {
                    content.push(json!({"type": "text", "text": m.content}));
                }
                for t in &m.tool_calls {
                    let input: Value = serde_json::from_str(&t.arguments).unwrap_or_else(|_| json!({}));
                    content.push(json!({
                        "type": "tool_use",
                        "id": t.id,
                        "name": t.name,
                        "input": input,
                    }));
                }
                if !content.is_empty() {
                    // Gabung dengan blok assistant sebelumnya jika ada.
                    if let Some(last) = out.last_mut() {
                        if last["role"] == "assistant" {
                            last["content"].as_array_mut().unwrap().extend(content);
                            continue;
                        }
                    }
                    out.push(json!({"role": "assistant", "content": content}));
                }
            }
            "tool" => {
                pending_tool_results.push(json!({
                    "type": "tool_result",
                    "tool_use_id": m.tool_call_id.clone().unwrap_or_default(),
                    "content": m.content,
                }));
            }
            _ => {}
        }
    }
    flush_tools(&mut out, &mut pending_tool_results);

    let mut body = json!({
        "model": model,
        "max_tokens": max_output,
        "messages": out,
        "stream": stream,
    });
    if let Some(t) = opts.temperature {
        body["temperature"] = json!(t);
    }
    if !tools.is_empty() {
        body["tools"] = Value::Array(
            tools
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "input_schema": t.parameters,
                    })
                })
                .collect(),
        );
    }
    if let Some(s) = system {
        body["system"] = json!(s);
    }
    body
}

/// Penampung tool call yang sedang di-stream.
#[derive(Default, Debug, Clone)]
pub struct ToolCallAcc {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// Akumulator OpenAI chat.completions chunk.
#[derive(Default)]
pub struct OpenAiAcc {
    pub text: String,
    pub reasoning: String,
    pub tools: Vec<ToolCallAcc>,
    pub finish_reason: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
}

pub enum OpenAiChunk {
    Text(String),
    Reasoning(String),
    Usage { input: i64, output: i64 },
    Error(String),
}

impl OpenAiAcc {
    /// Proses satu payload JSON chunk. Mengembalikan daftar delta untuk diteruskan ke sink.
    pub fn ingest(&mut self, value: &Value) -> Vec<OpenAiChunk> {
        let mut out = Vec::new();
        if let Some(err) = value.get("error") {
            let msg = err
                .get("message")
                .and_then(|m| m.as_str())
                .or_else(|| err.as_str())
                .unwrap_or("Provider mengirim error di tengah stream.");
            out.push(OpenAiChunk::Error(msg.to_string()));
            return out;
        }
        if let Some(usage) = value.get("usage").filter(|u| u.is_object()) {
            let input = usage.get("prompt_tokens").and_then(|v| v.as_i64()).unwrap_or(0);
            let output = usage.get("completion_tokens").and_then(|v| v.as_i64()).unwrap_or(0);
            if input > 0 || output > 0 {
                out.push(OpenAiChunk::Usage { input, output });
            }
        }
        let Some(choices) = value.get("choices").and_then(|c| c.as_array()) else {
            return out;
        };
        for choice in choices {
            if let Some(fr) = choice.get("finish_reason").and_then(|f| f.as_str()) {
                self.finish_reason = Some(fr.to_string());
            }
            let Some(delta) = choice.get("delta") else { continue };
            if let Some(r) = delta
                .get("reasoning_content")
                .or_else(|| delta.get("reasoning"))
                .and_then(|r| r.as_str())
            {
                if !r.is_empty() {
                    self.reasoning.push_str(r);
                    out.push(OpenAiChunk::Reasoning(r.to_string()));
                }
            }
            if let Some(t) = delta.get("content").and_then(|c| c.as_str()) {
                if !t.is_empty() {
                    self.text.push_str(t);
                    out.push(OpenAiChunk::Text(t.to_string()));
                }
            }
            if let Some(calls) = delta.get("tool_calls").and_then(|c| c.as_array()) {
                for c in calls {
                    let idx = c.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                    while self.tools.len() <= idx {
                        self.tools.push(ToolCallAcc::default());
                    }
                    let acc = &mut self.tools[idx];
                    if let Some(id) = c.get("id").and_then(|i| i.as_str()) {
                        if !id.is_empty() {
                            acc.id = id.to_string();
                        }
                    }
                    if let Some(func) = c.get("function") {
                        if let Some(name) = func.get("name").and_then(|n| n.as_str()) {
                            if !name.is_empty() {
                                acc.name.push_str(name);
                            }
                        }
                        if let Some(args) = func.get("arguments").and_then(|a| a.as_str()) {
                            acc.arguments.push_str(args);
                        }
                    }
                }
            }
        }
        out
    }

    pub fn finalize(&mut self) -> (String, String, Vec<ToolCall>) {
        let tools = self
            .tools
            .drain(..)
            .enumerate()
            .filter(|(_, t)| !t.name.is_empty())
            .map(|(i, t)| ToolCall {
                id: if t.id.is_empty() { format!("call_{i}") } else { t.id },
                name: t.name,
                arguments: if t.arguments.trim().is_empty() { "{}".into() } else { t.arguments },
            })
            .collect();
        (std::mem::take(&mut self.text), std::mem::take(&mut self.reasoning), tools)
    }
}

/// Akumulator Anthropic messages stream.
#[derive(Default)]
pub struct AnthropicAcc {
    pub text: String,
    pub reasoning: String,
    pub tools: Vec<ToolCallAcc>,
    pub finish_reason: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    /// Indeks blok saat ini (content_block_start / stop).
    current_block: Option<(usize, String)>,
}

pub enum AnthropicChunk {
    Text(String),
    Reasoning(String),
    Done,
    Error(String),
}

impl AnthropicAcc {
    pub fn ingest(&mut self, value: &Value) -> Vec<AnthropicChunk> {
        let mut out = Vec::new();
        match value.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "error" => {
                let msg = value
                    .pointer("/error/message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("Provider mengirim error di tengah stream.");
                out.push(AnthropicChunk::Error(msg.to_string()));
            }
            "message_start" => {
                if let Some(u) = value.pointer("/message/usage") {
                    if let Some(i) = u.get("input_tokens").and_then(|v| v.as_i64()) {
                        self.input_tokens = Some(i);
                    }
                    if let Some(o) = u.get("output_tokens").and_then(|v| v.as_i64()) {
                        self.output_tokens = Some(o);
                    }
                }
            }
            "content_block_start" => {
                let idx = value.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                let block = value.get("content_block").cloned().unwrap_or(Value::Null);
                let btype = block.get("type").and_then(|t| t.as_str()).unwrap_or("").to_string();
                match btype.as_str() {
                    "tool_use" => {
                        let tool_idx = self.tools.len();
                        self.tools.push(ToolCallAcc {
                            id: block.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                            name: block.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                            arguments: String::new(),
                        });
                        // Petakan indeks blok Anthropic ke indeks tool kita.
                        self.current_block = Some((idx, format!("tool:{tool_idx}")));
                    }
                    "thinking" => {
                        self.current_block = Some((idx, "thinking".into()));
                    }
                    _ => {
                        self.current_block = Some((idx, "text".into()));
                    }
                }
            }
            "content_block_delta" => {
                let delta = value.get("delta").cloned().unwrap_or(Value::Null);
                let dtype = delta.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match dtype {
                    "text_delta" => {
                        if let Some(t) = delta.get("text").and_then(|v| v.as_str()) {
                            if !t.is_empty() {
                                self.text.push_str(t);
                                out.push(AnthropicChunk::Text(t.to_string()));
                            }
                        }
                    }
                    "thinking_delta" => {
                        if let Some(t) = delta.get("thinking").and_then(|v| v.as_str()) {
                            if !t.is_empty() {
                                self.reasoning.push_str(t);
                                out.push(AnthropicChunk::Reasoning(t.to_string()));
                            }
                        }
                    }
                    "input_json_delta" => {
                        if let Some((_, kind)) = &self.current_block {
                            if let Some(rest) = kind.strip_prefix("tool:") {
                                if let Ok(tool_idx) = rest.parse::<usize>() {
                                    if let Some(partial) = delta.get("partial_json").and_then(|v| v.as_str()) {
                                        if let Some(tool) = self.tools.get_mut(tool_idx) {
                                            tool.arguments.push_str(partial);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(sr) = value.pointer("/delta/stop_reason").and_then(|v| v.as_str()) {
                    self.finish_reason = Some(sr.to_string());
                }
                if let Some(o) = value.pointer("/usage/output_tokens").and_then(|v| v.as_i64()) {
                    self.output_tokens = Some(o);
                }
                if let Some(i) = value.pointer("/usage/input_tokens").and_then(|v| v.as_i64()) {
                    self.input_tokens = Some(i);
                }
            }
            "message_stop" => out.push(AnthropicChunk::Done),
            _ => {}
        }
        out
    }

    pub fn finalize(&mut self) -> (String, String, Vec<ToolCall>) {
        let tools = self
            .tools
            .drain(..)
            .enumerate()
            .filter(|(_, t)| !t.name.is_empty())
            .map(|(i, t)| ToolCall {
                id: if t.id.is_empty() { format!("toolu_{i}") } else { t.id },
                name: t.name,
                arguments: if t.arguments.trim().is_empty() { "{}".into() } else { t.arguments },
            })
            .collect();
        (std::mem::take(&mut self.text), std::mem::take(&mut self.reasoning), tools)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::chat_types::ChatMessage;

    #[test]
    fn max_completion_tokens_rule() {
        assert!(prefers_max_completion_tokens("o3-mini"));
        assert!(prefers_max_completion_tokens("gpt-5"));
        assert!(prefers_max_completion_tokens("openai/o4-mini"));
        assert!(!prefers_max_completion_tokens("gpt-4o"));
        assert!(!prefers_max_completion_tokens("claude-sonnet-4-5"));
        assert!(!prefers_max_completion_tokens("mock-gpt-4o"));
    }

    #[test]
    fn openai_body_maps_tool_loop() {
        let msgs = vec![
            ChatMessage::user("halo"),
            ChatMessage::assistant(
                "",
                vec![ToolCall { id: "c1".into(), name: "list_dir".into(), arguments: r#"{"path":"."}"#.into() }],
            ),
            ChatMessage::tool_result("c1", "list_dir", "a.txt"),
        ];
        let body = build_openai_body(
            Some("sys"),
            "gpt-4o",
            &msgs,
            &[ToolSpec { name: "list_dir".into(), description: "d".into(), parameters: json!({"type":"object"}) }],
            1000,
            true,
            &RequestOptions::default(),
        );
        assert_eq!(body["max_tokens"], 1000);
        assert!(body.get("max_completion_tokens").is_none());
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][2]["tool_calls"][0]["function"]["name"], "list_dir");
        assert_eq!(body["messages"][3]["role"], "tool");
        assert_eq!(body["messages"][3]["tool_call_id"], "c1");
        assert_eq!(body["tools"][0]["function"]["parameters"]["type"], "object");
        assert_eq!(body["stream_options"]["include_usage"], true);
    }

    #[test]
    fn openai_body_for_reasoning_model_uses_max_completion_tokens() {
        let body = build_openai_body(
            None,
            "o3",
            &[ChatMessage::user("x")],
            &[],
            500,
            false,
            &RequestOptions { use_max_completion_tokens: true, temperature: None },
        );
        assert_eq!(body["max_completion_tokens"], 500);
        assert!(body.get("max_tokens").is_none());
        assert!(body.get("stream_options").is_none());
    }

    #[test]
    fn anthropic_body_groups_tool_results_and_tools() {
        let msgs = vec![
            ChatMessage::user("cek folder"),
            ChatMessage::assistant(
                "Saya lihat dulu.",
                vec![
                    ToolCall { id: "t1".into(), name: "list_dir".into(), arguments: r#"{"path":"."}"#.into() },
                    ToolCall { id: "t2".into(), name: "list_dir".into(), arguments: r#"{"path":"src"}"#.into() },
                ],
            ),
            ChatMessage::tool_result("t1", "list_dir", "a.txt"),
            ChatMessage::tool_result("t2", "list_dir", "b.txt"),
            ChatMessage::assistant("Selesai.", vec![]),
        ];
        let body = build_anthropic_body(
            Some("sys"),
            "claude-x",
            &msgs,
            &[ToolSpec { name: "list_dir".into(), description: "d".into(), parameters: json!({"type":"object","properties":{}}) }],
            4096,
            true,
            &RequestOptions::default(),
        );
        let arr = body["messages"].as_array().unwrap();
        // user, assistant, user(tool results x2 digabung), assistant
        assert_eq!(arr.len(), 4);
        assert_eq!(arr[1]["content"].as_array().unwrap().len(), 3); // text + 2 tool_use
        assert_eq!(arr[1]["content"][1]["type"], "tool_use");
        assert_eq!(arr[1]["content"][1]["input"]["path"], ".");
        assert_eq!(arr[2]["role"], "user");
        assert_eq!(arr[2]["content"].as_array().unwrap().len(), 2);
        assert_eq!(arr[2]["content"][0]["type"], "tool_result");
        assert_eq!(arr[2]["content"][0]["tool_use_id"], "t1");
        assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
        assert_eq!(body["max_tokens"], 4096);
        assert_eq!(body["system"], "sys");
        assert!(build_openai_body(Some("sys"), "gpt-4o", &msgs, &[], 10, false, &RequestOptions::default())["messages"][0]["role"] == "system");
    }

    #[test]
    fn openai_acc_streams_text_tools_and_usage() {
        let mut acc = OpenAiAcc::default();
        let chunks = [
            json!({"choices":[{"delta":{"reasoning_content":"pikir"}}]}),
            json!({"choices":[{"delta":{"content":"Ha"}}]}),
            json!({"choices":[{"delta":{"content":"lo"}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"read_file","arguments":"{\"pa"}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\"a.txt\"}"}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
            json!({"choices":[],"usage":{"prompt_tokens":50,"completion_tokens":7}}),
        ];
        let mut text = String::new();
        for c in &chunks {
            for e in acc.ingest(c) {
                match e {
                    OpenAiChunk::Text(t) => text.push_str(&t),
                    OpenAiChunk::Usage { input, output } => {
                        acc.input_tokens = Some(input);
                        acc.output_tokens = Some(output);
                    }
                    _ => {}
                }
            }
        }
        let (t, r, tools) = acc.finalize();
        assert_eq!(text, "Halo");
        assert_eq!(t, "Halo");
        assert_eq!(r, "pikir");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].id, "c1");
        assert_eq!(tools[0].arguments, "{\"path\":\"a.txt\"}");
        assert_eq!(acc.finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(acc.input_tokens, Some(50));
        assert_eq!(acc.output_tokens, Some(7));
    }

    #[test]
    fn anthropic_acc_streams_thinking_text_and_tool() {
        let mut acc = AnthropicAcc::default();
        let chunks = [
            json!({"type":"message_start","message":{"usage":{"input_tokens":40,"output_tokens":1}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Oke"}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_1","name":"list_dir","input":{}}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"path\":"}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"\"src\"}"}}),
            json!({"type":"content_block_stop","index":2}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":12}}),
            json!({"type":"message_stop"}),
        ];
        let mut text = String::new();
        let mut done = false;
        for c in &chunks {
            for e in acc.ingest(c) {
                match e {
                    AnthropicChunk::Text(t) => text.push_str(&t),
                    AnthropicChunk::Done => done = true,
                    _ => {}
                }
            }
        }
        let (t, r, tools) = acc.finalize();
        assert_eq!(text, "Oke");
        assert_eq!(t, "Oke");
        assert_eq!(r, "hmm");
        assert!(done);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].id, "toolu_1");
        assert_eq!(tools[0].name, "list_dir");
        assert_eq!(tools[0].arguments, "{\"path\":\"src\"}");
        assert_eq!(acc.finish_reason.as_deref(), Some("tool_use"));
        assert_eq!(acc.input_tokens, Some(40));
        assert_eq!(acc.output_tokens, Some(12));
    }

    #[test]
    fn stream_error_payload_is_surfaced() {
        let mut acc = OpenAiAcc::default();
        let out = acc.ingest(&json!({"error":{"message":"overloaded"}}));
        assert!(matches!(&out[0], OpenAiChunk::Error(m) if m == "overloaded"));
        let mut a2 = AnthropicAcc::default();
        let out2 = a2.ingest(&json!({"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}));
        assert!(matches!(&out2[0], AnthropicChunk::Error(m) if m == "Overloaded"));
    }
}

