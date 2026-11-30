//! Pure alert decisions (no I/O), so every threshold and timing rule is unit-tested.

use serde::{Deserialize, Serialize};

use crate::platform::volume::VolumeUsage;

pub const DAY: i64 = 86_400;
/// While space stays low, remind at most this often.
pub const REMIND_EVERY: i64 = DAY;
pub const DIGEST_EVERY: i64 = 7 * DAY;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpaceLevel {
    #[default]
    Ok,
    Low,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AlertPrefs {
    pub enabled: bool,
    /// Alert when free space falls below this percentage (5–60).
    pub low_percent: u8,
    /// Critical alert below this percentage (1–50, lower than `low_percent`).
    pub critical_percent: u8,
    pub weekly_digest: bool,
    pub big_file_alert: bool,
    /// New files at least this big (GB, decimal) trigger an alert.
    pub big_file_gb: u32,
    /// Unix seconds; no alerts before this time.
    pub snoozed_until: i64,
}

impl Default for AlertPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            low_percent: 20,
            critical_percent: 10,
            weekly_digest: true,
            big_file_alert: true,
            big_file_gb: 5,
            snoozed_until: 0,
        }
    }
}

impl AlertPrefs {
    pub fn validate(&self) -> Result<(), String> {
        if !(5..=60).contains(&self.low_percent) {
            return Err("low-space alert must be between 5% and 60%".into());
        }
        if self.critical_percent == 0 || self.critical_percent >= self.low_percent {
            return Err("critical alert must be above 0% and below the low-space alert".into());
        }
        if !(1..=1000).contains(&self.big_file_gb) {
            return Err("big-file alert must be 1–1000 GB".into());
        }
        Ok(())
    }
}

/// What the monitor remembers between checks (persisted).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MonitorState {
    pub last_level: SpaceLevel,
    pub last_alert_at: i64,
    pub last_digest_at: i64,
}

pub fn free_percent(usage: &VolumeUsage) -> f64 {
    if usage.total_bytes == 0 {
        return 100.0;
    }
    usage.available_bytes as f64 * 100.0 / usage.total_bytes as f64
}

pub fn level_for(usage: &VolumeUsage, prefs: &AlertPrefs) -> SpaceLevel {
    let free = free_percent(usage);
    if free < f64::from(prefs.critical_percent) {
        SpaceLevel::Critical
    } else if free < f64::from(prefs.low_percent) {
        SpaceLevel::Low
    } else {
        SpaceLevel::Ok
    }
}

/// Decide whether to send a space alert now. Updates `state` when an alert is sent
/// and whenever the level changes.
pub fn space_alert(
    usage: &VolumeUsage,
    prefs: &AlertPrefs,
    state: &mut MonitorState,
    now: i64,
) -> Option<SpaceLevel> {
    // While disabled or snoozed, leave the state untouched so the alert fires when they end.
    if !prefs.enabled || now < prefs.snoozed_until {
        return None;
    }
    let level = level_for(usage, prefs);
    let previous = state.last_level;
    state.last_level = level;
    if level == SpaceLevel::Ok {
        return None;
    }
    let worse = level > previous;
    let reminder_due = now - state.last_alert_at >= REMIND_EVERY;
    if worse || reminder_due {
        state.last_alert_at = now;
        Some(level)
    } else {
        None
    }
}

/// Weekly digest due? Records the send time when it returns true.
pub fn digest_due(prefs: &AlertPrefs, state: &mut MonitorState, now: i64) -> bool {
    if !prefs.enabled || !prefs.weekly_digest || now < prefs.snoozed_until {
        return false;
    }
    if state.last_digest_at == 0 {
        // First run: start the weekly clock instead of alerting immediately.
        state.last_digest_at = now;
        return false;
    }
    if now - state.last_digest_at >= DIGEST_EVERY {
        state.last_digest_at = now;
        return true;
    }
    false
}

/// Window in which a file counts as "new" (long enough for a slow multi-GB download).
pub const NEW_FILE_WINDOW: i64 = 3_600;

/// A file that is new (created within `NEW_FILE_WINDOW`) and at least the configured size.
pub fn is_big_new_file(size: u64, created: i64, prefs: &AlertPrefs, now: i64) -> bool {
    prefs.enabled
        && prefs.big_file_alert
        && now >= prefs.snoozed_until
        && size >= u64::from(prefs.big_file_gb) * 1_000_000_000
        && now - created <= NEW_FILE_WINDOW
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(free_pct: u64) -> VolumeUsage {
        VolumeUsage {
            total_bytes: 1_000_000_000_000,
            available_bytes: free_pct * 10_000_000_000,
        }
    }

    #[test]
    fn levels_follow_thresholds() {
        let p = AlertPrefs::default();
        assert_eq!(level_for(&usage(31), &p), SpaceLevel::Ok);
        assert_eq!(
            level_for(&usage(20), &p),
            SpaceLevel::Ok,
            "exactly 20% is not below 20%"
        );
        assert_eq!(level_for(&usage(19), &p), SpaceLevel::Low);
        assert_eq!(level_for(&usage(9), &p), SpaceLevel::Critical);
        let empty = VolumeUsage {
            total_bytes: 0,
            available_bytes: 0,
        };
        assert_eq!(level_for(&empty, &p), SpaceLevel::Ok);
    }

    #[test]
    fn alerts_when_getting_worse_then_daily_reminders() {
        let p = AlertPrefs::default();
        let mut s = MonitorState::default();
        assert_eq!(space_alert(&usage(30), &p, &mut s, 1_000), None);
        assert_eq!(
            space_alert(&usage(15), &p, &mut s, 2_000),
            Some(SpaceLevel::Low)
        );
        // Same level an hour later: quiet.
        assert_eq!(space_alert(&usage(15), &p, &mut s, 2_000 + 3_600), None);
        // Worse: alert immediately even within 24 h.
        assert_eq!(
            space_alert(&usage(5), &p, &mut s, 2_000 + 7_200),
            Some(SpaceLevel::Critical)
        );
        // Still critical next day: reminder.
        assert_eq!(
            space_alert(&usage(5), &p, &mut s, 2_000 + 7_200 + DAY),
            Some(SpaceLevel::Critical)
        );
        // Recovered: no alert, level reset so a later drop alerts again.
        assert_eq!(space_alert(&usage(40), &p, &mut s, 2_000 + 2 * DAY), None);
        assert_eq!(s.last_level, SpaceLevel::Ok);
        assert_eq!(
            space_alert(&usage(15), &p, &mut s, 2_000 + 2 * DAY + 60),
            Some(SpaceLevel::Low)
        );
    }

    #[test]
    fn respects_disabled_and_snooze() {
        let mut s = MonitorState::default();
        let off = AlertPrefs {
            enabled: false,
            ..AlertPrefs::default()
        };
        assert_eq!(space_alert(&usage(5), &off, &mut s, 1_000), None);
        let snoozed = AlertPrefs {
            snoozed_until: 5_000,
            ..AlertPrefs::default()
        };
        let mut s = MonitorState::default();
        assert_eq!(space_alert(&usage(5), &snoozed, &mut s, 1_000), None);
        assert_eq!(
            space_alert(&usage(5), &snoozed, &mut s, 5_000),
            Some(SpaceLevel::Critical)
        );
    }

    #[test]
    fn weekly_digest_timing() {
        let p = AlertPrefs::default();
        let mut s = MonitorState::default();
        assert!(
            !digest_due(&p, &mut s, 1_000),
            "first run only starts the clock"
        );
        assert!(!digest_due(&p, &mut s, 1_000 + DIGEST_EVERY - 1));
        assert!(digest_due(&p, &mut s, 1_000 + DIGEST_EVERY));
        assert!(!digest_due(&p, &mut s, 1_000 + DIGEST_EVERY + 10));
        let off = AlertPrefs {
            weekly_digest: false,
            ..AlertPrefs::default()
        };
        assert!(!digest_due(&off, &mut s, 1_000 + 3 * DIGEST_EVERY));
    }

    #[test]
    fn big_new_files() {
        let p = AlertPrefs::default();
        assert!(is_big_new_file(5_000_000_000, 1_000, &p, 1_100));
        assert!(
            !is_big_new_file(4_999_999_999, 1_000, &p, 1_100),
            "below 5 GB"
        );
        assert!(
            is_big_new_file(9_000_000_000, 1_000, &p, 1_000 + NEW_FILE_WINDOW),
            "slow download still new"
        );
        assert!(
            !is_big_new_file(9_000_000_000, 1_000, &p, 1_000 + NEW_FILE_WINDOW + 1),
            "not new"
        );
        let off = AlertPrefs {
            big_file_alert: false,
            ..AlertPrefs::default()
        };
        assert!(!is_big_new_file(9_000_000_000, 1_000, &off, 1_100));
    }

    #[test]
    fn validates_prefs() {
        assert!(AlertPrefs::default().validate().is_ok());
        assert!(
            AlertPrefs {
                low_percent: 4,
                ..AlertPrefs::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            AlertPrefs {
                low_percent: 61,
                ..AlertPrefs::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            AlertPrefs {
                critical_percent: 20,
                ..AlertPrefs::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            AlertPrefs {
                critical_percent: 0,
                ..AlertPrefs::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            AlertPrefs {
                big_file_gb: 0,
                ..AlertPrefs::default()
            }
            .validate()
            .is_err()
        );
    }
}
