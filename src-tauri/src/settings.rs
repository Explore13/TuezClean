//! User preferences, stored as JSON in the app data folder.
//! Missing or unreadable files fall back to defaults; writes are atomic (temp file + rename).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;

use crate::error::{AppError, AppResult};
use crate::explainer::provider::{AiProvider, valid_model};
use crate::monitor::rules::AlertPrefs;

pub const SETTINGS_FILE: &str = "settings.json";
const MAX_PINNED: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RecentsSort {
    #[default]
    LastOpened,
    Modified,
    Created,
    Added,
    Name,
    Size,
    Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RecentsGroup {
    #[default]
    None,
    Day,
    Kind,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RecentsPrefs {
    pub sort: RecentsSort,
    pub descending: bool,
    /// Look-back window in days (1–366).
    pub range_days: u32,
    pub group: RecentsGroup,
}

impl Default for RecentsPrefs {
    fn default() -> Self {
        Self {
            sort: RecentsSort::LastOpened,
            descending: true,
            range_days: 7,
            group: RecentsGroup::None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub pinned_folders: Vec<String>,
    pub show_hidden: bool,
    pub recents: RecentsPrefs,
    /// Extra folders the user never wants touched (added to the built-in protections).
    pub protected_paths: Vec<String>,
    /// Test builds only: perform real deletes instead of simulating them.
    pub allow_real_delete_in_debug: bool,
    pub alerts: AlertPrefs,
    /// Start TuezClean (in the menu bar) when you log in.
    pub open_at_login: bool,
    /// Suggestions the user chose to ignore forever.
    pub ignored_paths: Vec<String>,
    /// "Ask AI" with the local Ollama server (off by default).
    pub ai_enabled: bool,
    /// Ollama model used for explanations.
    pub ai_model: String,
    /// Who answers "Explain": Ollama on this Mac (default) or a cloud provider.
    pub ai_provider: AiProvider,
    /// Model chosen per cloud provider; a missing entry means the provider's default.
    pub ai_models: BTreeMap<AiProvider, String>,
}

impl Settings {
    /// The model for the chosen provider (Ollama: `ai_model`; cloud: chosen or default).
    pub fn active_model(&self) -> &str {
        if !self.ai_provider.is_cloud() {
            return &self.ai_model;
        }
        self.ai_models
            .get(&self.ai_provider)
            .map(String::as_str)
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| self.ai_provider.default_model())
    }
}

impl Settings {
    pub fn validate(&self) -> AppResult<()> {
        if self.pinned_folders.len() > MAX_PINNED {
            return Err(AppError::InvalidSettings(format!(
                "at most {MAX_PINNED} pinned folders"
            )));
        }
        if let Some(bad) = self
            .pinned_folders
            .iter()
            .find(|p| !Path::new(p).is_absolute())
        {
            return Err(AppError::InvalidSettings(format!(
                "pinned folder {bad} is not a full path"
            )));
        }
        if let Some(bad) = self
            .protected_paths
            .iter()
            .find(|p| !Path::new(p).is_absolute())
        {
            return Err(AppError::InvalidSettings(format!(
                "protected folder {bad} is not a full path"
            )));
        }
        if self.protected_paths.len() > 500 {
            return Err(AppError::InvalidSettings(
                "at most 500 protected folders".into(),
            ));
        }
        self.alerts.validate().map_err(AppError::InvalidSettings)?;
        if !self.ai_model.is_empty() && !valid_model(&self.ai_model) {
            return Err(AppError::InvalidSettings("invalid model name".into()));
        }
        if self
            .ai_models
            .iter()
            .any(|(p, m)| !p.is_cloud() || (!m.is_empty() && !valid_model(m)))
        {
            return Err(AppError::InvalidSettings("invalid model name".into()));
        }
        if self.ignored_paths.len() > 5_000 {
            return Err(AppError::InvalidSettings("too many ignored items".into()));
        }
        if !(1..=366).contains(&self.recents.range_days) {
            return Err(AppError::InvalidSettings(
                "Recents range must be 1–366 days".into(),
            ));
        }
        Ok(())
    }
}

pub struct SettingsStore {
    path: PathBuf,
    current: Mutex<Settings>,
}

impl SettingsStore {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(SETTINGS_FILE);
        let current = match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Settings>(&text) {
                Ok(s) if s.validate().is_ok() => s,
                Ok(_) | Err(_) => {
                    log::warn!("settings file invalid; using defaults");
                    Settings::default()
                }
            },
            Err(_) => Settings::default(),
        };
        Self {
            path,
            current: Mutex::new(current),
        }
    }

    pub fn get(&self) -> Settings {
        self.current
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn save(&self, settings: Settings) -> AppResult<Settings> {
        settings.validate()?;
        let json = serde_json::to_string_pretty(&settings)
            .map_err(|e| AppError::InvalidSettings(e.to_string()))?;
        let temp = self.path.with_extension("json.tmp");
        std::fs::write(&temp, json)?;
        std::fs::rename(&temp, &self.path)?;
        *self.current.lock().unwrap_or_else(PoisonError::into_inner) = settings.clone();
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::load(dir.path());
        assert_eq!(store.get(), Settings::default());
        assert_eq!(store.get().recents.range_days, 7);
    }

    #[test]
    fn saves_and_reloads() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::load(dir.path());
        let mut s = store.get();
        s.pinned_folders.push("/Users/me/Workspace".into());
        s.show_hidden = true;
        s.recents.sort = RecentsSort::Size;
        s.recents.group = RecentsGroup::Day;
        store.save(s.clone()).unwrap();
        assert_eq!(SettingsStore::load(dir.path()).get(), s);
        assert!(!dir.path().join("settings.json.tmp").exists());
    }

    #[test]
    fn rejects_invalid_settings_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::load(dir.path());
        let mut s = store.get();
        s.pinned_folders.push("relative/path".into());
        assert!(store.save(s).is_err());
        let mut s = store.get();
        s.recents.range_days = 0;
        assert!(store.save(s).is_err());
        assert!(!dir.path().join(SETTINGS_FILE).exists());
    }

    #[test]
    fn corrupt_or_partial_files_fall_back_safely() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(SETTINGS_FILE), "{not json").unwrap();
        assert_eq!(SettingsStore::load(dir.path()).get(), Settings::default());
        // Older/partial files: missing fields take defaults.
        std::fs::write(dir.path().join(SETTINGS_FILE), r#"{"showHidden": true}"#).unwrap();
        let s = SettingsStore::load(dir.path()).get();
        assert!(s.show_hidden);
        assert_eq!(s.recents, RecentsPrefs::default());
    }
}
