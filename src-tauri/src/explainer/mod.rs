//! "What is this folder?" using the local Ollama server. Privacy: only the folder path and
//! the names and sizes of its largest items are sent, never file contents, and only to
//! 127.0.0.1. Uses a minimal HTTP/1.1 client from the standard library (no extra dependency).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use crate::classifier::Level;
use crate::error::{AppError, AppResult};

const OLLAMA: ([u8; 4], u16) = ([127, 0, 0, 1], 11434);
const TIMEOUT: Duration = Duration::from_secs(90);
/// Children listed in the prompt.
const MAX_CHILDREN: usize = 20;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Explanation {
    /// AI's suggested level; the guard still decides what may be deleted.
    pub level: Option<Level>,
    pub text: String,
    pub model: String,
}

/// Name and size (bytes, `None` for folders without a known size) of the largest items.
pub fn describe_children(dir: &Path) -> Vec<(String, Option<u64>)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items: Vec<(String, Option<u64>)> = entries
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let size = meta.is_file().then_some(meta.len());
            let mut name = e.file_name().to_string_lossy().into_owned();
            if meta.is_dir() {
                name.push('/');
            }
            Some((name, size))
        })
        .collect();
    items.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    items.truncate(MAX_CHILDREN);
    items
}

pub fn build_prompt(
    path: &str,
    total_size: Option<u64>,
    children: &[(String, Option<u64>)],
) -> String {
    let mut listing = String::new();
    for (name, size) in children {
        match size {
            Some(s) => listing.push_str(&format!("- {name} ({:.1} MB)\n", *s as f64 / 1e6)),
            None => listing.push_str(&format!("- {name}\n")),
        }
    }
    let size = total_size.map_or_else(String::new, |s| {
        format!(" It uses {:.1} GB.", s as f64 / 1e9)
    });
    format!(
        "You help a Mac user understand their disk. Folder: {path}.{size}\n\
         Some items inside:\n{listing}\n\
         Reply in this exact format, nothing else:\n\
         LEVEL: safe | review | keep\n\
         <one or two short, plain sentences: what this folder is, and whether deleting it is safe and why>\n\
         Use safe only for caches or build output that is recreated automatically; keep for personal \
         files, app data, or anything you are unsure about."
    )
}

/// Parse "LEVEL: safe\nexplanation…". Unknown levels become `None` (shown without a dot).
pub fn parse_reply(reply: &str) -> (Option<Level>, String) {
    let mut lines = reply.trim().lines();
    let first = lines.next().unwrap_or_default().trim().to_ascii_lowercase();
    let level = first
        .strip_prefix("level:")
        .map(str::trim)
        .and_then(|l| match l {
            "safe" => Some(Level::Safe),
            "review" => Some(Level::Review),
            "keep" => Some(Level::Keep),
            _ => None,
        });
    let text = if level.is_some() || first.starts_with("level:") {
        lines.collect::<Vec<_>>().join(" ")
    } else {
        reply.trim().to_owned()
    };
    (level, text.trim().to_owned())
}

/// Decode an HTTP/1.1 response body (Content-Length, chunked, or read-to-close).
pub fn http_body(raw: &[u8]) -> AppResult<(u16, Vec<u8>)> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| AppError::Explainer("bad response from Ollama".into()))?;
    let head = String::from_utf8_lossy(&raw[..split]).to_ascii_lowercase();
    let body = &raw[split + 4..];
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| AppError::Explainer("bad response from Ollama".into()))?;
    if !head.contains("transfer-encoding: chunked") {
        return Ok((status, body.to_vec()));
    }
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let line_end = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| AppError::Explainer("bad chunked response".into()))?;
        let size_text = String::from_utf8_lossy(&rest[..line_end]);
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| AppError::Explainer("bad chunked response".into()))?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            break;
        }
        if rest.len() < size + 2 {
            return Err(AppError::Explainer("truncated response".into()));
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
    Ok((status, out))
}

fn post_generate(model: &str, prompt: &str) -> AppResult<String> {
    let body = serde_json::json!({ "model": model, "prompt": prompt, "stream": false }).to_string();
    let addr = SocketAddr::from(OLLAMA);
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|_| {
        AppError::Explainer("Ollama is not running. Start it and try again.".into())
    })?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let request = format!(
        "POST /api/generate HTTP/1.1\r\nHost: 127.0.0.1:11434\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes())?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|_| AppError::Explainer("Ollama took too long to answer.".into()))?;
    let (status, body) = http_body(&raw)?;
    let json: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|_| AppError::Explainer("unexpected answer from Ollama".into()))?;
    if status != 200 {
        let msg = json["error"].as_str().unwrap_or("request failed");
        return Err(AppError::Explainer(format!("Ollama: {msg}")));
    }
    json["response"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| AppError::Explainer("unexpected answer from Ollama".into()))
}

pub fn explain(path: &Path, total_size: Option<u64>, model: &str) -> AppResult<Explanation> {
    if model.trim().is_empty() {
        return Err(AppError::Explainer(
            "choose a model in Settings first".into(),
        ));
    }
    let children = describe_children(path);
    let prompt = build_prompt(&path.to_string_lossy(), total_size, &children);
    let reply = post_generate(model, &prompt)?;
    let (level, text) = parse_reply(&reply);
    Ok(Explanation {
        level,
        text,
        model: model.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_has_names_and_sizes_only() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("secret-notes.txt"), b"PRIVATE CONTENT").unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        let children = describe_children(dir.path());
        let prompt = build_prompt("/Users/me/x", Some(2_000_000_000), &children);
        assert!(prompt.contains("secret-notes.txt"));
        assert!(prompt.contains("sub/"));
        assert!(prompt.contains("2.0 GB"));
        assert!(
            !prompt.contains("PRIVATE CONTENT"),
            "file contents must never be sent"
        );
    }

    #[test]
    fn parses_replies() {
        assert_eq!(
            parse_reply("LEVEL: safe\nTurborepo cache. Rebuilt on next build."),
            (
                Some(Level::Safe),
                "Turborepo cache. Rebuilt on next build.".into()
            )
        );
        assert_eq!(parse_reply("level: KEEP\nPhotos.").0, Some(Level::Keep));
        assert_eq!(parse_reply("LEVEL: maybe\nNot sure.").0, None);
        assert_eq!(parse_reply("Just text."), (None, "Just text.".into()));
    }

    #[test]
    fn decodes_plain_and_chunked_http() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(http_body(plain).unwrap(), (200, b"{}".to_vec()));
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"a\"\r\n3\r\n:1}\r\n0\r\n\r\n";
        assert_eq!(http_body(chunked).unwrap(), (200, b"{\"a\":1}".to_vec()));
        assert!(http_body(b"garbage").is_err());
        assert!(http_body(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n").is_err());
    }

    #[test]
    fn needs_a_model() {
        let dir = tempfile::tempdir().unwrap();
        assert!(explain(dir.path(), None, " ").is_err());
    }
}
