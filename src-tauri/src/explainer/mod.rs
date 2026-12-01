//! "What is this?" using an AI model: the local Ollama server (default) or a cloud provider the
//! user picked in Settings. Privacy: only the item's path and the names and sizes of its largest
//! items are sent, never file contents. Cloud providers get the path with the home folder shortened
//! to `~`. Ollama is called with a minimal HTTP/1.1 client from the standard library, cloud
//! providers through the built-in curl (no extra dependency).

pub mod cloud;
pub mod provider;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use crate::classifier::Level;
use crate::error::{AppError, AppResult};
pub use provider::AiProvider;

const OLLAMA: ([u8; 4], u16) = ([127, 0, 0, 1], 11434);
const TIMEOUT: Duration = Duration::from_secs(90);
/// Children listed in the prompt.
const MAX_CHILDREN: usize = 20;

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Explanation {
    /// AI's suggested level; the guard still decides what may be deleted.
    pub level: Option<Level>,
    /// What the item is.
    pub what: String,
    /// What happens if it is deleted.
    pub risk: String,
    /// What could stop working.
    pub breaks: String,
    /// What will not be affected.
    pub unaffected: String,
    /// How to get it back.
    pub restore: String,
    pub model: String,
    pub provider: AiProvider,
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
    is_dir: bool,
    total_size: Option<u64>,
    children: &[(String, Option<u64>)],
) -> String {
    let size = total_size.map_or_else(String::new, |s| {
        if s >= 1_000_000_000 {
            format!(" It uses {:.1} GB.", s as f64 / 1e9)
        } else {
            format!(" It uses {:.1} MB.", s as f64 / 1e6)
        }
    });
    let mut listing = String::new();
    if is_dir {
        listing.push_str("Some items inside:\n");
        for (name, size) in children {
            match size {
                Some(s) => listing.push_str(&format!("- {name} ({:.1} MB)\n", *s as f64 / 1e6)),
                None => listing.push_str(&format!("- {name}\n")),
            }
        }
    }
    let kind = if is_dir { "Folder" } else { "File" };
    format!(
        "You help a Mac user decide whether to delete something. {kind}: {path}.{size}\n{listing}\n\
         Reply in exactly this format, one short plain sentence per line, nothing else:\n\
         LEVEL: safe | review | keep\n\
         WHAT: what this {} is and which app or tool uses it\n\
         RISK: what happens if it is deleted\n\
         BREAKS: what could stop working or need setting up again (say \"Nothing\" if nothing)\n\
         SAFE: what will not be affected\n\
         RESTORE: how to get it back if needed\n\
         Use safe only for caches or build output that is recreated automatically; keep for personal \
         files, app data, or anything you are unsure about.",
        kind.to_lowercase()
    )
}

/// Parse the labelled reply. Unknown or missing sections stay empty; if no section is found,
/// the whole reply becomes `what` so nothing the model said is lost.
pub fn parse_reply(reply: &str) -> Explanation {
    let mut out = Explanation::default();
    let mut current: Option<&str> = None;
    let mut found = false;
    for raw in reply.trim().lines() {
        let line = raw.trim().trim_start_matches(['*', '-', ' ']);
        let upper = line.to_ascii_uppercase();
        let section = ["LEVEL", "WHAT", "RISK", "BREAKS", "SAFE", "RESTORE"]
            .into_iter()
            .find(|k| upper.starts_with(&format!("{k}:")));
        let text = match section {
            Some(k) => {
                found = true;
                current = Some(k);
                line[k.len() + 1..].trim()
            }
            None => line,
        };
        if text.is_empty() {
            continue;
        }
        let target = match current {
            Some("LEVEL") => {
                out.level = match text.to_ascii_lowercase().trim_matches(['*', '.', ' ']) {
                    "safe" => Some(Level::Safe),
                    "review" => Some(Level::Review),
                    "keep" => Some(Level::Keep),
                    _ => None,
                };
                continue;
            }
            Some("RISK") => &mut out.risk,
            Some("BREAKS") => &mut out.breaks,
            Some("SAFE") => &mut out.unaffected,
            Some("RESTORE") => &mut out.restore,
            _ => &mut out.what,
        };
        if !target.is_empty() {
            target.push(' ');
        }
        target.push_str(text);
    }
    if !found {
        out.what = reply.trim().to_owned();
    }
    out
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

/// Which model answers, and the API key for cloud providers.
pub struct AiChoice<'a> {
    pub provider: AiProvider,
    pub model: &'a str,
    pub api_key: Option<&'a str>,
}

/// `~/...` instead of `/Users/<name>/...`, so cloud providers do not learn the account name.
pub fn shorten_home(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.to_string_lossy()),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

/// Send one prompt to the chosen provider and return the raw answer.
pub fn ask(choice: &AiChoice<'_>, prompt: &str) -> AppResult<String> {
    if choice.model.trim().is_empty() {
        return Err(AppError::Explainer(
            "choose a model in Settings first".into(),
        ));
    }
    if !choice.provider.is_cloud() {
        return post_generate(choice.model, prompt);
    }
    let key = choice.api_key.ok_or_else(|| {
        AppError::Explainer(format!(
            "add your {} API key in Settings first",
            choice.provider.label()
        ))
    })?;
    let request = choice.provider.request(choice.model, key, prompt);
    cloud::send(choice.provider, &request)
}

/// Explain a file or folder. Only its path, size and (for folders) item names and sizes are sent.
pub fn explain(
    path: &Path,
    total_size: Option<u64>,
    choice: &AiChoice<'_>,
    home: &Path,
) -> AppResult<Explanation> {
    let is_dir = path.is_dir();
    let children = if is_dir {
        describe_children(path)
    } else {
        Vec::new()
    };
    let shown = if choice.provider.is_cloud() {
        shorten_home(path, home)
    } else {
        path.to_string_lossy().into_owned()
    };
    let prompt = build_prompt(&shown, is_dir, total_size, &children);
    let reply = ask(choice, &prompt)?;
    let mut explanation = parse_reply(&reply);
    explanation.model = choice.model.to_owned();
    explanation.provider = choice.provider;
    Ok(explanation)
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
        let prompt = build_prompt("/Users/me/x", true, Some(2_000_000_000), &children);
        assert!(prompt.contains("secret-notes.txt"));
        assert!(prompt.contains("sub/"));
        assert!(prompt.contains("2.0 GB"));
        assert!(prompt.contains("BREAKS:"));
        assert!(
            !prompt.contains("PRIVATE CONTENT"),
            "file contents must never be sent"
        );
        let file_prompt = build_prompt("/Users/me/a.dmg", false, Some(5_000_000), &[]);
        assert!(file_prompt.contains("File: /Users/me/a.dmg"));
        assert!(file_prompt.contains("5.0 MB"));
        assert!(!file_prompt.contains("items inside"));
    }

    #[test]
    fn parses_sectioned_replies() {
        let e = parse_reply(
            "LEVEL: safe\nWHAT: Turborepo build cache.\nRISK: Next build is slower.\nBREAKS: Nothing.\nSAFE: Your source code.\nRESTORE: Run the build again.",
        );
        assert_eq!(e.level, Some(Level::Safe));
        assert_eq!(e.what, "Turborepo build cache.");
        assert_eq!(e.risk, "Next build is slower.");
        assert_eq!(e.breaks, "Nothing.");
        assert_eq!(e.unaffected, "Your source code.");
        assert_eq!(e.restore, "Run the build again.");
    }

    #[test]
    fn tolerates_markdown_case_and_wrapped_lines() {
        let e = parse_reply(
            "**level:** keep\n- what: Photos library.\n  It holds all photos.\nrisk: Photos are lost.",
        );
        assert_eq!(e.level, Some(Level::Keep));
        assert_eq!(e.what, "Photos library. It holds all photos.");
        assert_eq!(e.risk, "Photos are lost.");
    }

    #[test]
    fn unstructured_reply_is_kept_whole() {
        let e = parse_reply("It is a cache folder for Xcode.");
        assert_eq!(e.level, None);
        assert_eq!(e.what, "It is a cache folder for Xcode.");
        assert_eq!(parse_reply("LEVEL: maybe\nWHAT: x").level, None);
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
        let ollama = AiChoice {
            provider: AiProvider::Ollama,
            model: " ",
            api_key: None,
        };
        assert!(explain(dir.path(), None, &ollama, dir.path()).is_err());
        let no_key = AiChoice {
            provider: AiProvider::Gemini,
            model: "gemini-flash-lite-latest",
            api_key: None,
        };
        let err = explain(dir.path(), None, &no_key, dir.path()).unwrap_err();
        assert!(err.to_string().contains("API key"));
    }

    #[test]
    fn home_is_shortened_for_cloud_providers() {
        let home = Path::new("/Users/me");
        assert_eq!(
            shorten_home(Path::new("/Users/me/Downloads/x.dmg"), home),
            "~/Downloads/x.dmg"
        );
        assert_eq!(shorten_home(home, home), "~");
        assert_eq!(
            shorten_home(Path::new("/Library/Caches"), home),
            "/Library/Caches"
        );
    }
}
