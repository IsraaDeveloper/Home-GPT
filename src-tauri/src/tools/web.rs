//! Tool web: ambil URL dan ubah HTML sederhana menjadi teks.

use serde_json::{json, Value};

use crate::tools::{ToolCtx, ToolError, ToolOutcome};

const MAX_BYTES: usize = 300 * 1024;
const MAX_CHARS: usize = 30_000;

pub async fn fetch_url(ctx: &ToolCtx<'_>, args: &Value) -> Result<ToolOutcome, ToolError> {
    let raw_url = args.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
    if raw_url.is_empty() {
        return Err(ToolError::new("validation", "Field 'url' wajib diisi."));
    }
    let parsed = url::Url::parse(raw_url).map_err(|_| ToolError::new("validation", "URL tidak valid. Sertakan http:// atau https://."))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(ToolError::new("validation", "Hanya URL http atau https yang didukung."));
    }
    let format = args.get("format").and_then(|v| v.as_str()).unwrap_or("text");

    let started = std::time::Instant::now();
    let client = ctx.http.clone();
    let resp = client
        .get(parsed.clone())
        .timeout(std::time::Duration::from_secs(25))
        .header(reqwest::header::ACCEPT, "text/html,application/xhtml+xml,text/plain;q=0.9,*/*;q=0.5")
        .header(reqwest::header::USER_AGENT, crate::providers::http::USER_AGENT)
        .send()
        .await
        .map_err(|e| {
            ToolError::new(
                "network",
                if e.is_timeout() {
                    "Waktu habis saat mengambil URL.".to_string()
                } else if e.is_connect() {
                    "Tidak bisa terhubung ke URL tersebut.".to_string()
                } else {
                    format!("Permintaan gagal: {e}")
                },
            )
        })?;
    let status = resp.status();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let final_url = resp.url().to_string();
    let bytes = resp.bytes().await.map_err(|e| ToolError::new("network", format!("Gagal membaca isi URL: {e}")))?;
    let truncated = bytes.len() > MAX_BYTES;
    let slice = &bytes[..bytes.len().min(MAX_BYTES)];
    let raw = String::from_utf8_lossy(slice).into_owned();

    if !status.is_success() {
        return Err(ToolError::new(
            "http",
            format!("URL mengembalikan status {}. {}", status.as_u16(), raw.chars().take(300).collect::<String>()),
        ));
    }

    let is_html = content_type.contains("html") || (!content_type.contains("json") && raw.trim_start().starts_with('<'));
    let mut text = if is_html && format != "html" {
        html_to_text(&raw)
    } else {
        raw
    };
    let mut cut_note = String::new();
    if text.chars().count() > MAX_CHARS {
        text = text.chars().take(MAX_CHARS).collect();
        cut_note = format!("\n\n[... konten dipotong di {MAX_CHARS} karakter]");
    }
    let content = format!(
        "URL: {final_url}\nStatus: {}\nTipe: {}\n\n{}{}{}",
        status.as_u16(),
        if content_type.is_empty() { "tidak diketahui" } else { &content_type },
        text.trim(),
        cut_note,
        if truncated { "\n[... respons dipotong di 300 KB]" } else { "" }
    );
    Ok(ToolOutcome {
        ok: true,
        content,
        preview: format!("Ambil {final_url} ({status})"),
        data: Some(json!({
            "kind": "fetch",
            "url": final_url,
            "status": status.as_u16(),
            "contentType": content_type,
            "durationMs": started.elapsed().as_millis() as u64,
        })),
        cancelled: false,
    })
}

/// Pembersih HTML sederhana tanpa dependensi berat: buang script/style, ubah tag blok
/// menjadi baris baru, decode entitas umum, rapikan spasi.
pub fn html_to_text(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len() / 2);
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            // Cari penutup tag
            if let Some(rel_end) = html[i..].find('>') {
                let end = i + rel_end;
                let tag = &lower[i..=end];
                let tag_name: String = tag
                    .trim_start_matches('<')
                    .trim_start_matches('/')
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                // Lewati <script> dan <style> sampai penutupnya
                if (tag_name == "script" || tag_name == "style" || tag_name == "noscript") && !tag.starts_with("</") {
                    let close = format!("</{tag_name}");
                    if let Some(rel) = lower[end..].find(&close) {
                        let after = end + rel;
                        if let Some(gt) = html[after..].find('>') {
                            i = after + gt + 1;
                            continue;
                        }
                    }
                    break;
                }
                match tag_name.as_str() {
                    "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "section" | "article" | "header" | "footer" | "blockquote" | "pre" | "table" | "ul" | "ol" => {
                        if tag_name == "li" {
                            out.push_str("\n- ");
                        } else if tag_name == "tr" {
                            out.push('\n');
                        } else if tag_name.starts_with('h') && tag_name.len() == 2 {
                            out.push_str("\n\n");
                        } else {
                            out.push('\n');
                        }
                    }
                    "td" | "th" => out.push_str(" | "),
                    _ => {}
                }
                i = end + 1;
                continue;
            }
        }
        // Entitas umum
        if bytes[i] == b'&' {
            if let Some(semi) = html[i..].find(';') {
                if semi <= 8 {
                    let ent = &lower[i + 1..i + semi];
                    let decoded = match ent {
                        "amp" => Some("&"),
                        "lt" => Some("<"),
                        "gt" => Some(">"),
                        "quot" => Some("\""),
                        "apos" | "#39" => Some("'"),
                        "nbsp" => Some(" "),
                        "mdash" => Some("—"),
                        "ndash" => Some("–"),
                        "hellip" => Some("…"),
                        _ => None,
                    };
                    if let Some(d) = decoded {
                        out.push_str(d);
                        i = i + semi + 1;
                        continue;
                    }
                }
            }
        }
        // Salin karakter UTF-8 penuh
        let ch = html[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    // Rapikan: trim spasi tiap baris, buang baris kosong berlebih
    let mut cleaned = String::with_capacity(out.len());
    let mut blank_run = 0;
    for line in out.lines() {
        let l = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if l.is_empty() {
            blank_run += 1;
            if blank_run <= 1 {
                cleaned.push('\n');
            }
        } else {
            blank_run = 0;
            cleaned.push_str(&l);
            cleaned.push('\n');
        }
    }
    cleaned.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_scripts_and_tags() {
        let html = "<html><head><style>body{color:red}</style><script>alert('x')</script></head><body><h1>Judul</h1><p>Halo &amp; selamat <b>datang</b></p><ul><li>satu</li><li>dua</li></ul></body></html>";
        let t = html_to_text(html);
        assert!(!t.contains("alert"));
        assert!(!t.contains("color:red"));
        assert!(t.contains("Judul"));
        assert!(t.contains("Halo & selamat datang"));
        assert!(t.contains("- satu"));
        assert!(t.contains("- dua"));
    }

    #[test]
    fn keeps_plain_text() {
        assert_eq!(html_to_text("baris satu\nbaris dua"), "baris satu\nbaris dua");
    }
}
