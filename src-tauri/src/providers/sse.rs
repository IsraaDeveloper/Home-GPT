//! Decoder Server-Sent Events yang tahan terhadap potongan TCP sembarang.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Default)]
pub struct SseDecoder {
    buf: String,
    event: Option<String>,
    data: Vec<String>,
}

impl SseDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Masukkan potongan teks dari jaringan; kembalikan event yang sudah lengkap.
    pub fn push(&mut self, chunk: &str) -> Vec<SseEvent> {
        self.buf.push_str(chunk);
        let mut out = Vec::new();
        loop {
            let Some(pos) = self.buf.find('\n') else { break };
            let mut line = self.buf[..pos].to_string();
            self.buf.drain(..=pos);
            if line.ends_with('\r') {
                line.pop();
            }
            self.process_line(&line, &mut out);
        }
        out
    }

    /// Selesaikan buffer di akhir stream (event terakhir tanpa baris kosong penutup).
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        if !self.buf.is_empty() {
            let line = std::mem::take(&mut self.buf);
            let line = line.trim_end_matches('\r');
            self.process_line(line, &mut out);
        }
        self.flush(&mut out);
        out
    }

    fn process_line(&mut self, line: &str, out: &mut Vec<SseEvent>) {
        if line.is_empty() {
            self.flush(out);
            return;
        }
        if line.starts_with(':') {
            return; // komentar / keep-alive
        }
        let (field, value) = match line.find(':') {
            Some(i) => {
                let v = &line[i + 1..];
                (&line[..i], v.strip_prefix(' ').unwrap_or(v))
            }
            None => (line, ""),
        };
        match field {
            "data" => self.data.push(value.to_string()),
            "event" => self.event = Some(value.to_string()),
            _ => {}
        }
    }

    fn flush(&mut self, out: &mut Vec<SseEvent>) {
        if self.data.is_empty() && self.event.is_none() {
            return;
        }
        let data = self.data.join("\n");
        let event = self.event.take();
        self.data.clear();
        out.push(SseEvent { event, data });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_events() {
        let mut d = SseDecoder::new();
        let ev = d.push("data: hello\n\ndata: world\n\n");
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].data, "hello");
        assert_eq!(ev[1].data, "world");
    }

    #[test]
    fn chunk_split_inside_line_and_crlf() {
        let mut d = SseDecoder::new();
        let mut all = Vec::new();
        for piece in ["da", "ta: {\"a\":", "1}\r", "\n\r\n", "event: delta\ndata: x\n", "\n"] {
            all.extend(d.push(piece));
        }
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].data, "{\"a\":1}");
        assert_eq!(all[1].event.as_deref(), Some("delta"));
        assert_eq!(all[1].data, "x");
    }

    #[test]
    fn comments_and_multiline_data() {
        let mut d = SseDecoder::new();
        let ev = d.push(": keep-alive\n\ndata: a\ndata: b\n\n");
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].data, "a\nb");
    }

    #[test]
    fn done_marker() {
        let mut d = SseDecoder::new();
        let ev = d.push("data: [DONE]\n\n");
        assert_eq!(ev[0].data, "[DONE]");
    }

    #[test]
    fn finish_flushes_trailing_event() {
        let mut d = SseDecoder::new();
        assert!(d.push("data: last").is_empty());
        let ev = d.finish();
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].data, "last");
    }
}
