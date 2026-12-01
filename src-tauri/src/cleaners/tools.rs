//! Find developer tools. Apps started from Finder do not get the terminal's PATH, so common
//! install locations (Homebrew, nvm, Volta, Bun, Cargo…) are searched explicitly.

use std::path::{Path, PathBuf};

const SYSTEM_DIRS: &[&str] = &[
    "/opt/homebrew/bin",
    "/usr/local/bin",
    "/usr/bin",
    "/bin",
    "/usr/sbin",
];
const HOME_DIRS: &[&str] = &[
    ".volta/bin",
    ".bun/bin",
    "Library/pnpm",
    ".local/bin",
    ".cargo/bin",
    ".yarn/bin",
];

/// Newest-first nvm Node bin folders (`~/.nvm/versions/node/v24.1.0/bin`).
fn nvm_bins(home: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(home.join(".nvm/versions/node")) else {
        return Vec::new();
    };
    let mut versions: Vec<(Vec<u64>, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let parts: Vec<u64> = name
                .trim_start_matches('v')
                .split('.')
                .map(str::parse)
                .collect::<Result<_, _>>()
                .ok()?;
            Some((parts, e.path().join("bin")))
        })
        .collect();
    versions.sort_by(|a, b| b.0.cmp(&a.0));
    versions.into_iter().map(|(_, p)| p).collect()
}

/// All folders searched, in order.
pub fn search_dirs(home: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = SYSTEM_DIRS.iter().map(PathBuf::from).collect();
    dirs.extend(HOME_DIRS.iter().map(|d| home.join(d)));
    dirs.extend(nvm_bins(home));
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs
}

/// PATH for child processes, so tools can find their own helpers (e.g. npm needs node).
pub fn search_path_env() -> std::ffi::OsString {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    std::env::join_paths(search_dirs(&home)).unwrap_or_default()
}

/// Absolute path of an executable named `name`, if installed.
pub fn find_tool(name: &str, home: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    if name.contains('/') {
        return None;
    }
    search_dirs(home)
        .into_iter()
        .map(|d| d.join(name))
        .find(|p| {
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn finds_system_tools_and_rejects_paths_in_names() {
        let home = tempfile::tempdir().unwrap();
        assert!(find_tool("ls", home.path()).is_some());
        assert!(find_tool("tuezclean-no-such-tool", home.path()).is_none());
        assert!(find_tool("../bin/ls", home.path()).is_none());
    }

    #[test]
    fn prefers_newest_nvm_version_and_needs_exec_bit() {
        let home = tempfile::tempdir().unwrap();
        for v in ["v18.20.0", "v24.16.0", "v22.1.0"] {
            let bin = home.path().join(format!(".nvm/versions/node/{v}/bin"));
            std::fs::create_dir_all(&bin).unwrap();
            let tool = bin.join("tuezclean-fake-npm");
            std::fs::write(&tool, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let found = find_tool("tuezclean-fake-npm", home.path()).unwrap();
        assert!(
            found.to_string_lossy().contains("v24.16.0"),
            "{}",
            found.display()
        );

        let plain = home.path().join(".local/bin");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join("tuezclean-not-exec"), "x").unwrap();
        assert!(find_tool("tuezclean-not-exec", home.path()).is_none());
    }
}
