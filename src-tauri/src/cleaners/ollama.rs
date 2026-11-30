//! Ollama models: listed with `ollama list`, removed with `ollama rm <name>`.
//! A name is only accepted if it appears in the current list (no arbitrary arguments).

use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use super::{ToolRun, run_with_timeout, tools::find_tool};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OllamaModel {
    pub name: String,
    /// Size as Ollama prints it ("6.6 GB").
    pub size_text: String,
    /// Parsed bytes (decimal units), if the size could be read.
    pub size: Option<i64>,
    pub modified: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OllamaStatus {
    pub available: bool,
    pub unavailable_reason: Option<String>,
    pub models: Vec<OllamaModel>,
}

/// "6.6 GB" → 6_600_000_000. Ollama uses decimal units.
pub fn parse_size(text: &str) -> Option<i64> {
    let mut parts = text.split_whitespace();
    let value: f64 = parts.next()?.parse().ok()?;
    let unit = match parts.next()? {
        "B" => 1.0,
        "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    Some((value * unit).round() as i64)
}

/// Parse `ollama list` output (columns separated by 2+ spaces; header first).
pub fn parse_list(output: &str) -> Vec<OllamaModel> {
    output
        .lines()
        .skip(1)
        .filter_map(|line| {
            let cols: Vec<&str> = line
                .split("  ")
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .collect();
            let name = (*cols.first()?).to_owned();
            if name.is_empty() || name.contains(char::is_whitespace) {
                return None;
            }
            let size_text = cols.get(2).map(|s| (*s).to_owned()).unwrap_or_default();
            Some(OllamaModel {
                size: parse_size(&size_text),
                size_text,
                modified: cols.get(3).map(|s| (*s).to_owned()).unwrap_or_default(),
                name,
            })
        })
        .collect()
}

pub fn status(home: &Path) -> OllamaStatus {
    let Some(tool) = find_tool("ollama", home) else {
        return OllamaStatus {
            available: false,
            unavailable_reason: Some("Ollama is not installed.".into()),
            models: vec![],
        };
    };
    match run_with_timeout(&tool, &["list"], Duration::from_secs(20)) {
        Ok((true, out)) => OllamaStatus {
            available: true,
            unavailable_reason: None,
            models: parse_list(&out),
        },
        _ => OllamaStatus {
            available: false,
            unavailable_reason: Some("Ollama is not running. Start it and try again.".into()),
            models: vec![],
        },
    }
}

/// Remove one model. The name must be in the current `ollama list`.
pub fn remove(home: &Path, name: &str, dry_run: bool) -> AppResult<ToolRun> {
    let current = status(home);
    if !current.available {
        return Err(AppError::Cleaner(
            current.unavailable_reason.unwrap_or_default(),
        ));
    }
    let model = current
        .models
        .iter()
        .find(|m| m.name == name)
        .ok_or_else(|| AppError::Cleaner(format!("{name} is not an installed model")))?;
    let tool = find_tool("ollama", home)
        .ok_or_else(|| AppError::Cleaner("Ollama is not installed".into()))?;
    let command = format!("{} rm {}", tool.display(), model.name);
    if dry_run {
        return Ok(ToolRun {
            id: format!("ollama:{name}"),
            command,
            success: true,
            freed: None,
            output: "Test build: the command was not run.".into(),
            simulated: true,
        });
    }
    let (success, output) =
        run_with_timeout(&tool, &["rm", &model.name], Duration::from_secs(120))?;
    Ok(ToolRun {
        id: format!("ollama:{name}"),
        command,
        success,
        freed: success.then_some(model.size).flatten(),
        output,
        simulated: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "NAME                 ID              SIZE      MODIFIED     \nqwen3.5:latest       6488c96fa5fa    6.6 GB    4 months ago    \nqwen2.5-coder:14b    9ec8897f747e    9.0 GB    4 months ago    \ntiny:1b              aaaaaaaaaaaa    800 MB    2 days ago\n";

    #[test]
    fn parses_ollama_list() {
        let models = parse_list(SAMPLE);
        assert_eq!(models.len(), 3);
        assert_eq!(models[0].name, "qwen3.5:latest");
        assert_eq!(models[0].size_text, "6.6 GB");
        assert_eq!(models[0].size, Some(6_600_000_000));
        assert_eq!(models[2].size, Some(800_000_000));
        assert_eq!(models[1].modified, "4 months ago");
    }

    #[test]
    fn parses_sizes() {
        assert_eq!(parse_size("9.0 GB"), Some(9_000_000_000));
        assert_eq!(parse_size("512 KB"), Some(512_000));
        assert_eq!(parse_size("1 PB"), None);
        assert_eq!(parse_size("lots"), None);
    }

    #[test]
    fn empty_or_header_only_output() {
        assert!(parse_list("").is_empty());
        assert!(parse_list("NAME ID SIZE MODIFIED\n").is_empty());
    }
}
