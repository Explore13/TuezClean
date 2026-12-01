//! HTTPS calls to cloud AI providers through the built-in `/usr/bin/curl` (macOS TLS, no extra
//! dependency). The whole request, including the API key, goes to curl on stdin as a config file,
//! so the key never appears in the process list. Only HTTPS is allowed.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::provider::{AiProvider, CloudRequest, error_message};
use crate::error::{AppError, AppResult};

const CURL: &str = "/usr/bin/curl";
const TIMEOUT_SECS: u64 = 60;

/// Quote a value for a curl config file (`"..."` with backslash escapes).
fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The curl config for one request. The status code is printed on its own last line.
pub fn curl_config(req: &CloudRequest) -> String {
    let mut lines = vec![
        format!("url = {}", quote(&req.url)),
        "request = \"POST\"".to_owned(),
        "header = \"Content-Type: application/json\"".to_owned(),
    ];
    for (name, value) in &req.headers {
        lines.push(format!("header = {}", quote(&format!("{name}: {value}"))));
    }
    lines.push(format!("data-binary = {}", quote(&req.body)));
    lines.push("write-out = \"\\n%{http_code}\"".to_owned());
    lines.join("\n") + "\n"
}

/// Split curl's output into the body and the status code from the last line.
pub fn split_status(output: &str) -> Option<(u16, &str)> {
    let (body, code) = output.rsplit_once('\n')?;
    Some((code.trim().parse().ok()?, body))
}

/// Send one request and return the answer text.
pub fn send(provider: AiProvider, req: &CloudRequest) -> AppResult<String> {
    if !req.url.starts_with("https://") {
        return Err(AppError::Explainer(
            "only HTTPS addresses are allowed".into(),
        ));
    }
    let name = provider.label();
    let mut child = Command::new(CURL)
        .args([
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--max-time",
            &TIMEOUT_SECS.to_string(),
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| AppError::Explainer("could not start curl".into()))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(curl_config(req).as_bytes())?;
    }
    // Read output on threads so a large reply can never fill the pipe and block curl.
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        if let Some(s) = stdout.as_mut() {
            let _ = s.read_to_string(&mut out);
        }
        out
    });
    let deadline = Instant::now() + Duration::from_secs(TIMEOUT_SECS + 5);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::Explainer(format!(
                "{name} took too long to answer."
            )));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let output = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(AppError::Explainer(format!(
            "Could not reach {name}. Check your internet connection."
        )));
    }
    let (code, body) = split_status(&output)
        .ok_or_else(|| AppError::Explainer(format!("unexpected answer from {name}")))?;
    let json: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    match code {
        200..=299 => provider
            .reply_text(&json)
            .ok_or_else(|| AppError::Explainer(format!("{name} returned no answer."))),
        401 | 403 => Err(AppError::Explainer(format!(
            "{name} did not accept the API key. Check it in Settings."
        ))),
        429 => Err(AppError::Explainer(format!(
            "{name} says the limit or quota is used up. Try again later."
        ))),
        _ => Err(AppError::Explainer(format!(
            "{name}: {}",
            error_message(&json).unwrap_or("request failed")
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_escapes_quotes_backslashes_and_newlines() {
        let req = CloudRequest {
            url: "https://example.com/v1".into(),
            headers: vec![("x-api-key".into(), "KEY".into())],
            body: r#"{"text":"a \"b\" \\ c\nd"}"#.into(),
        };
        let config = curl_config(&req);
        assert!(config.contains("url = \"https://example.com/v1\""));
        assert!(config.contains("header = \"x-api-key: KEY\""));
        assert!(config.contains(r#"data-binary = "{\"text\":\"a \\\"b\\\" \\\\ c\\nd\"}""#));
        // Every value sits on one line: no raw newline inside a quoted value.
        assert_eq!(config.lines().count(), 6);
    }

    #[test]
    fn splits_status_from_body() {
        assert_eq!(split_status("{\"a\":1}\n200"), Some((200, "{\"a\":1}")));
        assert_eq!(
            split_status("line1\nline2\n401"),
            Some((401, "line1\nline2"))
        );
        assert_eq!(split_status("no status"), None);
    }

    #[test]
    fn refuses_plain_http() {
        let req = CloudRequest {
            url: "http://example.com".into(),
            headers: Vec::new(),
            body: String::new(),
        };
        assert!(send(AiProvider::OpenAi, &req).is_err());
    }
}
