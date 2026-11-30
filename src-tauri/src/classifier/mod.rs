//! Turns the index into cleanup suggestions using the bundled `rules.json`.
//! Rules are data: add a rule there, not code here. Protected items are never suggested.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::index::{EntryView, IndexReader};
use crate::safety::Guard;

const RULES_JSON: &str = include_str!("../../resources/rules.json");
/// Most items per category; categories are shown largest first.
pub const MAX_PER_RULE: u32 = 2_000;
const DAY: i64 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Safe,
    Review,
    Keep,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Match {
    pub folder_names: Vec<String>,
    pub paths: Vec<String>,
    pub children_of: Vec<String>,
    pub extensions: Vec<String>,
    pub older_than_days: Option<u32>,
    pub project_inactive_days: Option<u32>,
    pub files_at_least_bytes: Option<i64>,
    pub inside_project: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub level: Level,
    pub title: String,
    #[serde(rename = "match")]
    pub matcher: Match,
    pub reason: String,
    pub restore: String,
}

pub fn load_rules() -> AppResult<Vec<Rule>> {
    serde_json::from_str(RULES_JSON).map_err(|e| AppError::Rules(e.to_string()))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: i64,
    pub modified: Option<i64>,
    /// For project caches: when the project itself last changed.
    pub last_activity: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub rule_id: String,
    pub level: Level,
    pub title: String,
    pub reason: String,
    pub restore: String,
    pub items: Vec<Suggestion>,
    pub total: i64,
}

fn expand_home(pattern: &str, home: &Path) -> PathBuf {
    match pattern.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(pattern),
    }
}

/// When a project last changed: newest mtime among its own files (not caches or .git internals),
/// plus git activity (HEAD, index, logs). `None` if the folder cannot be read.
pub fn project_last_activity(project: &Path) -> Option<i64> {
    let entries = fs::read_dir(project).ok()?;
    let mut latest = fs::symlink_metadata(project).ok().map(|m| m.mtime());
    for entry in entries.flatten() {
        let name = entry.file_name();
        if crate::scanner::is_summarized_folder(&name) || name == ".git" || name == ".DS_Store" {
            continue;
        }
        if let Ok(m) = entry.metadata() {
            latest = latest.max(Some(m.mtime()));
        }
    }
    for git_file in [
        ".git/HEAD",
        ".git/index",
        ".git/logs/HEAD",
        ".git/FETCH_HEAD",
    ] {
        if let Ok(m) = fs::symlink_metadata(project.join(git_file)) {
            latest = latest.max(Some(m.mtime()));
        }
    }
    latest
}

fn is_gradle_project(dir: &Path) -> bool {
    [
        "build.gradle",
        "build.gradle.kts",
        "settings.gradle",
        "settings.gradle.kts",
        "gradlew",
    ]
    .iter()
    .any(|f| dir.join(f).exists())
}

fn extension_matches(path: &str, extensions: &[String]) -> bool {
    extensions.is_empty()
        || Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Candidates for a rule from the index (before conditions are applied).
fn candidates(rule: &Rule, index: &IndexReader, home: &Path) -> AppResult<Vec<EntryView>> {
    let m = &rule.matcher;
    let mut out = Vec::new();
    if !m.folder_names.is_empty() {
        let names: Vec<&str> = m.folder_names.iter().map(String::as_str).collect();
        out.extend(index.dirs_named(&names, MAX_PER_RULE)?);
    }
    for pattern in &m.paths {
        let shown = expand_home(pattern, home);
        if let Some(id) = index
            .data_path(&shown)
            .and_then(|d| index.find_by_path(&d).transpose())
            .transpose()?
        {
            out.push(index.entry(id)?);
        }
    }
    for pattern in &m.children_of {
        let shown = expand_home(pattern, home);
        if let Some(id) = index
            .data_path(&shown)
            .and_then(|d| index.find_by_path(&d).transpose())
            .transpose()?
        {
            out.extend(index.children(id, MAX_PER_RULE)?);
        }
    }
    if let Some(min) = m.files_at_least_bytes {
        out.extend(index.files_at_least(min, MAX_PER_RULE)?);
    }
    Ok(out)
}

/// Apply the rule's conditions to one candidate. Returns the project activity when relevant.
fn passes(rule: &Rule, entry: &EntryView, now: i64) -> Option<Option<i64>> {
    let m = &rule.matcher;
    if !extension_matches(&entry.path, &m.extensions) {
        return None;
    }
    if let Some(days) = m.older_than_days {
        let newest = entry.modified.max(entry.created);
        if newest.is_none_or(|t| now - t < i64::from(days) * DAY) {
            return None;
        }
    }
    let parent = Path::new(&entry.path).parent()?;
    if m.inside_project && !is_gradle_project(parent) {
        return None;
    }
    if let Some(days) = m.project_inactive_days {
        let activity = project_last_activity(parent)?;
        if now - activity < i64::from(days) * DAY {
            return None;
        }
        return Some(Some(activity));
    }
    Some(None)
}

/// All suggestions, one category per rule (rules earlier in the file win when an item matches several).
/// `ignored` paths (chosen by the user) are never suggested.
pub fn suggestions(
    rules: &[Rule],
    index: &IndexReader,
    guard: &Guard,
    home: &Path,
    now: i64,
    ignored: &HashSet<String>,
) -> AppResult<Vec<Category>> {
    let mut seen: HashSet<String> = ignored.clone();
    let mut categories = Vec::new();
    for rule in rules {
        let mut items = Vec::new();
        for entry in candidates(rule, index, home)? {
            // The index can be older than the disk: skip items that are already gone.
            if seen.contains(&entry.path)
                || entry.size <= 0
                || fs::symlink_metadata(&entry.path).is_err()
            {
                continue;
            }
            let Some(last_activity) = passes(rule, &entry, now) else {
                continue;
            };
            // Never suggest protected items (full checks run again at delete time).
            if guard.check_static(Path::new(&entry.path)).is_err() {
                continue;
            }
            seen.insert(entry.path.clone());
            items.push(Suggestion {
                path: entry.path,
                name: entry.name,
                is_dir: entry.is_dir,
                size: entry.size,
                modified: entry.modified,
                last_activity,
            });
        }
        if items.is_empty() {
            continue;
        }
        items.sort_by_key(|i| std::cmp::Reverse(i.size));
        categories.push(Category {
            rule_id: rule.id.clone(),
            level: rule.level,
            title: rule.title.clone(),
            reason: rule.reason.clone(),
            restore: rule.restore.clone(),
            total: items.iter().map(|i| i.size).sum(),
            items,
        });
    }
    categories.sort_by_key(|c| std::cmp::Reverse(c.total));
    Ok(categories)
}

/// Safety level for one live path (Files view dot). Keep = protected; otherwise the first rule
/// whose name/place pattern matches; `None` when no rule applies.
pub fn classify_path(rules: &[Rule], guard: &Guard, home: &Path, path: &Path) -> Option<Level> {
    if guard.check_static(path).is_err() {
        return Some(Level::Keep);
    }
    matching_rule(rules, home, path).map(|r| r.level)
}

/// The first rule whose name/place pattern matches `path` (project caches only when the
/// project is inactive). Does not check protection; callers do that with the guard.
pub fn matching_rule<'a>(rules: &'a [Rule], home: &Path, path: &Path) -> Option<&'a Rule> {
    let name = path.file_name()?.to_str()?;
    let parent = path.parent()?;
    let path_str = path.to_string_lossy();
    rules.iter().find(|rule| {
        let m = &rule.matcher;
        let by_name = m.folder_names.iter().any(|n| n == name)
            && (!m.inside_project || is_gradle_project(parent));
        let by_path = m.paths.iter().any(|p| expand_home(p, home) == path);
        let by_parent = m.children_of.iter().any(|p| expand_home(p, home) == parent)
            && extension_matches(&path_str, &m.extensions)
            && m.older_than_days.is_none();
        if !(by_name || by_path || by_parent) {
            return false;
        }
        // Project caches are only suggested when the project is inactive.
        if let Some(days) = m.project_inactive_days {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
                .unwrap_or(0);
            let Some(activity) = project_last_activity(parent) else {
                return false;
            };
            if now - activity < i64::from(days) * DAY {
                return false;
            }
        }
        true
    })
}

#[cfg(test)]
mod tests;
