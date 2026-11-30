//! Map Data-volume paths to the paths users know.
//!
//! The scanner walks `/System/Volumes/Data`. macOS exposes most of it at the
//! root through firmlinks (`/System/Volumes/Data/Users` is `/Users`). The list
//! lives in `/usr/share/firmlinks` as `<root path>\t<path inside Data volume>`.

use std::path::{Path, PathBuf};

pub const DATA_VOLUME: &str = "/System/Volumes/Data";
const FIRMLINKS_FILE: &str = "/usr/share/firmlinks";

#[derive(Debug, Clone)]
pub struct DisplayPaths {
    data_root: PathBuf,
    /// (path inside Data volume, path shown to the user), longest first.
    links: Vec<(PathBuf, PathBuf)>,
}

impl DisplayPaths {
    /// Load the system firmlink table. Falls back to identity mapping if it cannot be read.
    pub fn system() -> Self {
        match std::fs::read_to_string(FIRMLINKS_FILE) {
            Ok(text) => Self::parse(Path::new(DATA_VOLUME), &text),
            Err(err) => {
                log::warn!("cannot read {FIRMLINKS_FILE}: {err}; showing raw paths");
                Self::identity()
            }
        }
    }

    /// No mapping: paths are shown exactly as stored (used for scans outside the Data volume and in tests).
    pub fn identity() -> Self {
        Self {
            data_root: PathBuf::new(),
            links: Vec::new(),
        }
    }

    pub fn parse(data_root: &Path, text: &str) -> Self {
        let mut links: Vec<(PathBuf, PathBuf)> = text
            .lines()
            .filter_map(|line| {
                let (shown, inside) = line.split_once('\t')?;
                let shown = shown.trim();
                let inside = inside.trim();
                (shown.starts_with('/') && !inside.is_empty())
                    .then(|| (data_root.join(inside), PathBuf::from(shown)))
            })
            .collect();
        links.sort_by_key(|(inside, _)| std::cmp::Reverse(inside.as_os_str().len()));
        Self {
            data_root: data_root.to_path_buf(),
            links,
        }
    }

    /// Inverse of `display`: the Data-volume path for a path the user sees (`/Users/a` →
    /// `/System/Volumes/Data/Users/a`). Paths already inside the Data volume are returned as-is.
    /// `None` when the path is not on the Data volume (e.g. the sealed system volume).
    pub fn to_data_path(&self, shown_path: &Path) -> Option<PathBuf> {
        if self.data_root.as_os_str().is_empty() {
            return Some(shown_path.to_path_buf());
        }
        if shown_path.starts_with(&self.data_root) {
            return Some(shown_path.to_path_buf());
        }
        let best = self
            .links
            .iter()
            .filter(|(_, shown)| shown_path.starts_with(shown))
            .max_by_key(|(_, shown)| shown.as_os_str().len())?;
        let (inside, shown) = best;
        let rest = shown_path.strip_prefix(shown).ok()?;
        Some(if rest.as_os_str().is_empty() {
            inside.clone()
        } else {
            inside.join(rest)
        })
    }

    /// Path to show the user. Lossy only for names that are not valid UTF-8.
    pub fn display(&self, real: &Path) -> String {
        if !self.data_root.as_os_str().is_empty() {
            for (inside, shown) in &self.links {
                if let Ok(rest) = real.strip_prefix(inside) {
                    // Joining an empty remainder would add a trailing slash.
                    let mapped = if rest.as_os_str().is_empty() {
                        shown.clone()
                    } else {
                        shown.join(rest)
                    };
                    return mapped.to_string_lossy().into_owned();
                }
            }
        }
        real.to_string_lossy().into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "/Applications\tApplications\n/Users\tUsers\n/System/Library/Caches\tSystem/Library/Caches\n/usr/local\tusr/local\n";

    fn paths() -> DisplayPaths {
        DisplayPaths::parse(Path::new(DATA_VOLUME), SAMPLE)
    }

    #[test]
    fn maps_firmlinked_folders_to_root_paths() {
        let p = paths();
        assert_eq!(
            p.display(Path::new("/System/Volumes/Data/Users/a/file.txt")),
            "/Users/a/file.txt"
        );
        assert_eq!(
            p.display(Path::new("/System/Volumes/Data/usr/local/bin")),
            "/usr/local/bin"
        );
        assert_eq!(
            p.display(Path::new("/System/Volumes/Data/Applications")),
            "/Applications"
        );
    }

    #[test]
    fn uses_longest_matching_link() {
        assert_eq!(
            paths().display(Path::new("/System/Volumes/Data/System/Library/Caches/x")),
            "/System/Library/Caches/x"
        );
    }

    #[test]
    fn keeps_unlinked_paths_as_is() {
        assert_eq!(
            paths().display(Path::new("/System/Volumes/Data/.Spotlight-V100")),
            "/System/Volumes/Data/.Spotlight-V100"
        );
        assert_eq!(paths().display(Path::new("/tmp/x")), "/tmp/x");
    }

    #[test]
    fn prefix_match_is_by_component_not_string() {
        // "/System/Volumes/Data/UsersBackup" must not be treated as under "Users".
        assert_eq!(
            paths().display(Path::new("/System/Volumes/Data/UsersBackup")),
            "/System/Volumes/Data/UsersBackup"
        );
    }

    #[test]
    fn maps_shown_paths_back_to_the_data_volume() {
        let p = paths();
        assert_eq!(
            p.to_data_path(Path::new("/Users/a/file.txt")),
            Some(PathBuf::from("/System/Volumes/Data/Users/a/file.txt"))
        );
        assert_eq!(
            p.to_data_path(Path::new("/Applications")),
            Some(PathBuf::from("/System/Volumes/Data/Applications"))
        );
        assert_eq!(
            p.to_data_path(Path::new("/System/Library/Caches/x")),
            Some(PathBuf::from(
                "/System/Volumes/Data/System/Library/Caches/x"
            ))
        );
        assert_eq!(
            p.to_data_path(Path::new("/System/Volumes/Data/.Spotlight-V100")),
            Some(PathBuf::from("/System/Volumes/Data/.Spotlight-V100"))
        );
        // Sealed system volume: not indexed.
        assert_eq!(
            p.to_data_path(Path::new("/System/Library/CoreServices")),
            None
        );
        assert_eq!(p.to_data_path(Path::new("/UsersBackup")), None);
    }

    #[test]
    fn round_trips_display_and_data_paths() {
        let p = paths();
        for shown in [
            "/Users/me/Documents/a b.pdf",
            "/usr/local/bin/tool",
            "/Applications",
        ] {
            let data = p.to_data_path(Path::new(shown)).unwrap();
            assert_eq!(p.display(&data), shown);
        }
    }

    #[test]
    fn identity_mapping_passes_paths_through() {
        let p = DisplayPaths::identity();
        assert_eq!(
            p.to_data_path(Path::new("/tmp/x")),
            Some(PathBuf::from("/tmp/x"))
        );
    }

    #[test]
    fn ignores_malformed_lines() {
        let p = DisplayPaths::parse(Path::new(DATA_VOLUME), "garbage\n\t\nrelative\tx\n");
        assert_eq!(
            p.display(Path::new("/System/Volumes/Data/x")),
            "/System/Volumes/Data/x"
        );
    }
}
