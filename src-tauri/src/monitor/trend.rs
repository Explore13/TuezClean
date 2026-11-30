//! Free-space history: one sample per day (the latest check of that day), kept for a year.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::platform::volume::VolumeUsage;

pub const TREND_FILE: &str = "trend.json";
const KEEP_DAYS: usize = 366;
const DAY: i64 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrendPoint {
    pub time: i64,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

pub fn load(path: &Path) -> Vec<TrendPoint> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Add a sample: replaces an earlier sample from the same day, keeps the newest year, sorted.
pub fn add(points: &mut Vec<TrendPoint>, usage: &VolumeUsage, now: i64) {
    let day = now.div_euclid(DAY);
    points.retain(|p| p.time.div_euclid(DAY) != day);
    points.push(TrendPoint {
        time: now,
        total_bytes: usage.total_bytes,
        available_bytes: usage.available_bytes,
    });
    points.sort_by_key(|p| p.time);
    if points.len() > KEEP_DAYS {
        let excess = points.len() - KEEP_DAYS;
        points.drain(..excess);
    }
}

pub fn record(path: &Path, usage: &VolumeUsage, now: i64) {
    let mut points = load(path);
    add(&mut points, usage, now);
    let Ok(json) = serde_json::to_string(&points) else {
        return;
    };
    let temp = path.with_extension("json.tmp");
    if let Err(err) = std::fs::write(&temp, json).and_then(|()| std::fs::rename(&temp, path)) {
        log::warn!("could not save free-space history: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(free: u64) -> VolumeUsage {
        VolumeUsage {
            total_bytes: 1_000,
            available_bytes: free,
        }
    }

    #[test]
    fn one_point_per_day_latest_wins() {
        let mut points = Vec::new();
        add(&mut points, &usage(500), 10 * DAY + 100);
        add(&mut points, &usage(400), 10 * DAY + 5_000);
        add(&mut points, &usage(300), 11 * DAY + 1);
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].available_bytes, 400);
        assert_eq!(points[1].available_bytes, 300);
    }

    #[test]
    fn keeps_one_year() {
        let mut points = Vec::new();
        for d in 0..400 {
            add(&mut points, &usage(d), d as i64 * DAY);
        }
        assert_eq!(points.len(), KEEP_DAYS);
        assert_eq!(points[0].available_bytes, 400 - KEEP_DAYS as u64);
    }

    #[test]
    fn persists_and_tolerates_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(TREND_FILE);
        record(&path, &usage(42), DAY);
        assert_eq!(load(&path)[0].available_bytes, 42);
        std::fs::write(&path, "garbage").unwrap();
        assert!(load(&path).is_empty());
    }
}
