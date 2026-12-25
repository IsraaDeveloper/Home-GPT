//! Model internal untuk chat: pesan, tool call, dan hasil satu panggilan model.

use serde::{Deserialize, Serialize};

/// Satu tool call yang diminta model. Dipakai di M3 (tool use) dan sudah diuji di M2.
#[allow(dead_code)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// Pesan yang menjadi input ke provider (riwayat yang sudah dipadatkan).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
}

#[allow(dead_code)]
impl ChatMessage {
    pub fn user(text: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: text.into(),
            tool_calls: vec![],
            tool_call_id: None,
            tool_name: None,
        }
    }

    pub fn assistant(text: impl Into<String>, tool_calls: Vec<ToolCall>) -> Self {
        Self {
            role: "assistant".into(),
            content: text.into(),
            tool_calls,
            tool_call_id: None,
            tool_name: None,
        }
    }

    pub fn tool_result(call_id: impl Into<String>, name: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".into(),
            content: content.into(),
            tool_calls: vec![],
            tool_call_id: Some(call_id.into()),
            tool_name: Some(name.into()),
        }
    }
}

/// Hasil akhir satu panggilan model (setelah stream selesai).
#[derive(Clone, Debug, Default)]
pub struct Completion {
    pub text: String,
    pub reasoning: String,
    #[allow(dead_code)]
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    /// Dihentikan oleh tombol Stop (sebagian teks mungkin sudah terkirim).
    pub cancelled: bool,
}

/// Callback event selama streaming. Implementasi di commands memancarkan event Tauri.
pub trait StreamSink: Send + Sync {
    fn text(&self, delta: &str);
    fn reasoning(&self, delta: &str);
}

/// Sink tanpa efek untuk tes.
#[allow(dead_code)]
pub struct NullSink;

impl StreamSink for NullSink {
    fn text(&self, _delta: &str) {}
    fn reasoning(&self, _delta: &str) {}
}
