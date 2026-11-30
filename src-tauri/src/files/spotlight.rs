//! Spotlight access through the built-in `mdfind` / `mdls` tools (no extra dependency).
//! Arguments are passed directly to the process, never through a shell.

use std::collections::HashMap;
use std::process::Command;

use crate::error::{AppError, AppResult};

const MDFIND: &str = "/usr/bin/mdfind";
const MDLS: &str = "/usr/bin/mdls";
/// Paths per `mdls` call; keeps argument lists well under the OS limit.
const MDLS_CHUNK: usize = 100;

pub const ATTR_LAST_USED: &str = "kMDItemLastUsedDate";
pub const ATTR_DATE_ADDED: &str = "kMDItemDateAdded";

/// One `mdfind -attr` result: path plus the requested attributes that had values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotlightHit {
    pub path: String,
    pub attrs: HashMap<String, String>,
}

/// Run `mdfind -0 -onlyin <scope> <query> -attr ...` and parse the hits.
pub fn find(scope: &str, query: &str, attrs: &[&str]) -> AppResult<Vec<SpotlightHit>> {
    let mut cmd = Command::new(MDFIND);
    cmd.arg("-0").arg("-onlyin").arg(scope).arg(query);
    for attr in attrs {
        cmd.arg("-attr").arg(attr);
    }
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(AppError::Spotlight(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    Ok(parse_find_output(&String::from_utf8_lossy(&out.stdout)))
}

/// Records are NUL-separated: `<path>   <attr> = <value>   <attr> = <value>`.
pub fn parse_find_output(output: &str) -> Vec<SpotlightHit> {
    output
        .split('\0')
        .filter(|r| !r.trim().is_empty())
        .map(|record| {
            let record = record.trim_start_matches('\n');
            let (path, rest) = match record.find("   kMDItem") {
                Some(i) => (&record[..i], &record[i..]),
                None => (record, ""),
            };
            let mut attrs = HashMap::new();
            for part in rest.split("   ").filter(|p| !p.is_empty()) {
                if let Some((key, value)) = part.split_once(" = ") {
                    let value = value.trim();
                    if value != "(null)" {
                        attrs.insert(key.trim().to_owned(), value.trim_matches('"').to_owned());
                    }
                }
            }
            SpotlightHit {
                path: path.to_owned(),
                attrs,
            }
        })
        .collect()
}

/// "Last opened" dates for many paths. Paths without a date are absent from the map.
pub fn last_used_dates(paths: &[String]) -> AppResult<HashMap<String, i64>> {
    let mut dates = HashMap::new();
    for chunk in paths.chunks(MDLS_CHUNK) {
        let out = Command::new(MDLS)
            .arg("-raw")
            .arg("-name")
            .arg(ATTR_LAST_USED)
            .args(chunk)
            .output()?;
        // mdls exits non-zero if any path is missing but still prints values for the rest.
        let text = String::from_utf8_lossy(&out.stdout);
        let values: Vec<&str> = text.split('\0').collect();
        for (path, value) in chunk.iter().zip(values) {
            if let Some(ts) = parse_spotlight_date(value) {
                dates.insert(path.clone(), ts);
            }
        }
    }
    Ok(dates)
}

/// Parse `2026-11-30 15:36:06 +0000` to unix seconds. Returns `None` for `(null)` or bad input.
pub fn parse_spotlight_date(text: &str) -> Option<i64> {
    let text = text.trim();
    let (date, rest) = text.split_once(' ')?;
    let (time, offset) = rest.split_once(' ')?;
    let mut d = date.split('-').map(str::parse::<i64>);
    let (year, month, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let mut t = time.split(':').map(str::parse::<i64>);
    let (h, m, s) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..24).contains(&h)
        || !(0..60).contains(&m)
        || !(0..=60).contains(&s)
    {
        return None;
    }
    let sign = match offset.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits = offset.get(1..)?;
    if digits.len() != 4 {
        return None;
    }
    let off_h: i64 = digits.get(..2)?.parse().ok()?;
    let off_m: i64 = digits.get(2..)?.parse().ok()?;
    let offset_secs = sign * (off_h * 3600 + off_m * 60);
    Some(days_from_civil(year, month, day) * 86_400 + h * 3600 + m * 60 + s - offset_secs)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dates_with_offsets() {
        assert_eq!(parse_spotlight_date("1970-01-01 00:00:00 +0000"), Some(0));
        assert_eq!(
            parse_spotlight_date("2026-11-30 15:36:06 +0000"),
            Some(1_796_052_966)
        );
        // Same instant expressed in IST.
        assert_eq!(
            parse_spotlight_date("2026-11-30 21:06:06 +0530"),
            Some(1_796_052_966)
        );
        assert_eq!(
            parse_spotlight_date("2024-02-29 12:00:00 -0100"),
            Some(1_709_211_600)
        );
    }

    #[test]
    fn rejects_bad_dates() {
        for bad in [
            "(null)",
            "",
            "2026-13-01 00:00:00 +0000",
            "2026-11-30 25:00:00 +0000",
            "2026-11-30 10:00:00 0000",
            "2026-11-30T10:00:00Z",
        ] {
            assert_eq!(parse_spotlight_date(bad), None, "{bad}");
        }
    }

    #[test]
    fn parses_find_records_with_spaces_in_paths() {
        let out = "/Users/me/My Docs/a b.pdf   kMDItemLastUsedDate = 2026-11-30 13:21:30 +0000   kMDItemDateAdded = (null)\0/Users/me/x.txt\0";
        let hits = parse_find_output(out);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].path, "/Users/me/My Docs/a b.pdf");
        assert_eq!(
            hits[0].attrs.get(ATTR_LAST_USED).map(String::as_str),
            Some("2026-11-30 13:21:30 +0000")
        );
        assert!(
            !hits[0].attrs.contains_key(ATTR_DATE_ADDED),
            "(null) dropped"
        );
        assert_eq!(hits[1].path, "/Users/me/x.txt");
        assert!(hits[1].attrs.is_empty());
    }

    #[test]
    fn real_spotlight_query_runs() {
        // Read-only query scoped to a fresh temp dir: proves the command line is valid.
        let dir = tempfile::tempdir().unwrap();
        let scope = dir.path().to_str().unwrap();
        let hits = find(scope, "kMDItemFSName == '*'", &[ATTR_LAST_USED]).unwrap();
        assert!(hits.iter().all(|h| h.path.starts_with(scope)));
    }
}
