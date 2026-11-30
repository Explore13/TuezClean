//! Developer-tool cleaners. Each runs the tool's own cleanup command (never `rm`), with a
//! fixed argument list shown to the user before running. Path-based items (Gradle caches,
//! Android emulators, Xcode data) go through the normal guarded delete flow instead.

pub mod ollama;
pub mod tools;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::actions::delete::measure;
use crate::error::{AppError, AppResult};
use tools::find_tool;

/// Longest a cleanup command may run.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// Output kept for the result dialog.
const OUTPUT_TAIL: usize = 4_000;

/// A cleanup done by running the tool's own command.
#[derive(Debug, Clone)]
pub struct ToolCleaner {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub tool: &'static str,
    pub args: &'static [&'static str],
    /// Folders whose size shows what the command can free (measured before and after).
    pub measure: Vec<PathBuf>,
    /// Command that must succeed for the tool to be usable (e.g. Docker daemon running).
    pub ready_check: Option<&'static [&'static str]>,
}

pub fn tool_cleaners(home: &Path) -> Vec<ToolCleaner> {
    vec![
        ToolCleaner {
            id: "npm-cache",
            title: "npm cache",
            description: "Downloaded package archives. npm downloads them again when needed.",
            tool: "npm",
            args: &["cache", "clean", "--force"],
            measure: vec![home.join(".npm/_cacache")],
            ready_check: None,
        },
        ToolCleaner {
            id: "pnpm-store",
            title: "pnpm store",
            description: "Removes packages no project uses any more. Packages in use are kept.",
            tool: "pnpm",
            args: &["store", "prune"],
            measure: vec![
                home.join("Library/pnpm/store"),
                home.join(".local/share/pnpm/store"),
            ],
            ready_check: None,
        },
        ToolCleaner {
            id: "yarn-cache",
            title: "Yarn cache",
            description: "Downloaded package archives. Yarn downloads them again when needed.",
            tool: "yarn",
            args: &["cache", "clean"],
            measure: vec![home.join("Library/Caches/Yarn")],
            ready_check: None,
        },
        ToolCleaner {
            id: "homebrew-cleanup",
            title: "Homebrew old versions and downloads",
            description: "Removes outdated versions of installed formulae and old downloads.",
            tool: "brew",
            args: &["cleanup", "--prune=all"],
            measure: vec![home.join("Library/Caches/Homebrew")],
            ready_check: None,
        },
        ToolCleaner {
            id: "docker-prune",
            title: "Docker unused data",
            description: "Removes stopped containers, unused networks, dangling images, and build cache. Running containers and tagged images are kept.",
            tool: "docker",
            args: &["system", "prune", "--force"],
            measure: vec![],
            ready_check: Some(&["info"]),
        },
        ToolCleaner {
            id: "simulators-unavailable",
            title: "Unavailable iOS simulators",
            description: "Simulators for iOS versions no longer installed. They cannot run anyway.",
            tool: "xcrun",
            args: &["simctl", "delete", "unavailable"],
            measure: vec![home.join("Library/Developer/CoreSimulator/Devices")],
            ready_check: None,
        },
    ]
}

/// A developer folder removed through the guarded delete flow (Trash, undo).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DevPath {
    pub path: String,
    pub title: String,
    pub note: String,
    pub size: i64,
}

/// Developer folders that exist on this Mac, measured now.
pub fn dev_paths(home: &Path) -> Vec<DevPath> {
    let mut candidates: Vec<(PathBuf, String, &str)> = vec![
        (
            home.join(".gradle/caches"),
            "Gradle caches".into(),
            "Downloaded dependencies and build caches. Gradle downloads them again.",
        ),
        (
            home.join(".gradle/wrapper/dists"),
            "Gradle versions".into(),
            "Downloaded Gradle versions. Projects download the one they need again.",
        ),
        (
            home.join("Library/Developer/Xcode/DerivedData"),
            "Xcode build data".into(),
            "Rebuilt when you build in Xcode.",
        ),
        (
            home.join("Library/Developer/Xcode/iOS DeviceSupport"),
            "Xcode device support".into(),
            "Debug symbols for old iPhone versions. Recreated when a device connects.",
        ),
        (
            home.join("Library/Developer/Xcode/Archives"),
            "Xcode archives".into(),
            "Old app builds. Keep any you may need to re-upload or debug.",
        ),
        (
            home.join("Library/Developer/CoreSimulator/Caches"),
            "Simulator caches".into(),
            "Recreated by the simulator.",
        ),
    ];
    // Each Android emulator separately: they are often large and you may want to keep one.
    if let Ok(entries) = std::fs::read_dir(home.join(".android/avd")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "avd") {
                let name = path
                    .file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                candidates.push((
                    path,
                    format!("Android emulator {name}"),
                    "Its apps and data are lost; you can create it again in Android Studio.",
                ));
            }
        }
    }
    candidates
        .into_iter()
        .filter(|(p, _, _)| p.exists())
        .map(|(p, title, note)| DevPath {
            size: measure(&p),
            path: p.to_string_lossy().into_owned(),
            title,
            note: note.to_owned(),
        })
        .filter(|d| d.size > 0)
        .collect()
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub id: String,
    pub title: String,
    pub description: String,
    /// Exact command line shown to the user.
    pub command: String,
    pub available: bool,
    /// Why it cannot run (tool missing, Docker not running…).
    pub unavailable_reason: Option<String>,
    /// Current size of the folders it cleans (None when not measurable, e.g. Docker).
    pub size: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ToolRun {
    pub id: String,
    pub command: String,
    pub success: bool,
    pub freed: Option<i64>,
    pub output: String,
    pub simulated: bool,
}

fn command_line(path: &Path, args: &[&str]) -> String {
    let mut line = path.display().to_string();
    for a in args {
        line.push(' ');
        line.push_str(a);
    }
    line
}

fn measured(paths: &[PathBuf]) -> Option<i64> {
    let existing: Vec<&PathBuf> = paths.iter().filter(|p| p.exists()).collect();
    if paths.is_empty() || existing.is_empty() {
        return None;
    }
    Some(existing.iter().map(|p| measure(p)).sum())
}

/// Run a command with a timeout; returns (success, combined output tail).
pub fn run_with_timeout(
    program: &Path,
    args: &[&str],
    timeout: Duration,
) -> AppResult<(bool, String)> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("PATH", tools::search_path_env())
        .spawn()?;
    let started = Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::Cleaner(format!(
                "{} did not finish in time and was stopped",
                program.display()
            )));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let out = child.wait_with_output()?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    let tail = if text.len() > OUTPUT_TAIL {
        let start = text.len() - OUTPUT_TAIL;
        let start = (start..text.len())
            .find(|i| text.is_char_boundary(*i))
            .unwrap_or(start);
        format!("…{}", &text[start..])
    } else {
        text
    };
    Ok((out.status.success(), tail.trim().to_owned()))
}

pub fn status(cleaner: &ToolCleaner, home: &Path) -> ToolStatus {
    let tool = find_tool(cleaner.tool, home);
    let command = command_line(
        tool.as_deref().unwrap_or(Path::new(cleaner.tool)),
        cleaner.args,
    );
    let mut unavailable_reason = None;
    match &tool {
        None => unavailable_reason = Some(format!("{} is not installed.", cleaner.tool)),
        Some(path) => {
            if let Some(check) = cleaner.ready_check {
                match run_with_timeout(path, check, Duration::from_secs(20)) {
                    Ok((true, _)) => {}
                    _ => {
                        unavailable_reason = Some(format!(
                            "{} is not running. Start it and try again.",
                            cleaner
                                .title
                                .split_whitespace()
                                .next()
                                .unwrap_or(cleaner.tool)
                        ))
                    }
                }
            }
        }
    }
    ToolStatus {
        id: cleaner.id.to_owned(),
        title: cleaner.title.to_owned(),
        description: cleaner.description.to_owned(),
        command,
        available: unavailable_reason.is_none(),
        unavailable_reason,
        size: measured(&cleaner.measure),
    }
}

/// Run one cleaner. In a dry run nothing is executed.
pub fn run(cleaner: &ToolCleaner, home: &Path, dry_run: bool) -> AppResult<ToolRun> {
    let tool = find_tool(cleaner.tool, home)
        .ok_or_else(|| AppError::Cleaner(format!("{} is not installed", cleaner.tool)))?;
    let command = command_line(&tool, cleaner.args);
    if dry_run {
        log::info!("dry run: would run {command}");
        return Ok(ToolRun {
            id: cleaner.id.to_owned(),
            command,
            success: true,
            freed: None,
            output: "Test build: the command was not run.".into(),
            simulated: true,
        });
    }
    let before = measured(&cleaner.measure);
    let (success, output) = run_with_timeout(&tool, cleaner.args, COMMAND_TIMEOUT)?;
    let after = measured(&cleaner.measure);
    let freed = match (before, after) {
        (Some(b), Some(a)) => Some((b - a).max(0)),
        (Some(b), None) => Some(b),
        _ => None,
    };
    Ok(ToolRun {
        id: cleaner.id.to_owned(),
        command,
        success,
        freed,
        output,
        simulated: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_ids_are_unique_and_commands_are_fixed() {
        let home = Path::new("/Users/test");
        let cleaners = tool_cleaners(home);
        let mut ids: Vec<&str> = cleaners.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), cleaners.len());
        // No cleaner may run a raw delete.
        for c in &cleaners {
            assert!(!["rm", "rmdir", "find"].contains(&c.tool), "{}", c.id);
            assert!(
                c.args.iter().all(|a| !a.contains(' ')),
                "args must be separate: {}",
                c.id
            );
        }
    }

    #[test]
    fn missing_tool_is_reported_not_run() {
        let home = tempfile::tempdir().unwrap();
        let c = ToolCleaner {
            id: "x",
            title: "X tool",
            description: "",
            tool: "diskpilot-no-such-tool",
            args: &["clean"],
            measure: vec![],
            ready_check: None,
        };
        let s = status(&c, home.path());
        assert!(!s.available);
        assert!(s.unavailable_reason.unwrap().contains("not installed"));
        assert!(run(&c, home.path(), false).is_err());
    }

    #[test]
    fn runs_a_real_harmless_command_and_measures_freed_space() {
        let home = tempfile::tempdir().unwrap();
        let target = home.path().join("cache");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("blob"), vec![0u8; 64_000]).unwrap();
        // `true` stands in for a tool: it succeeds without touching anything.
        let c = ToolCleaner {
            id: "t",
            title: "T",
            description: "",
            tool: "true",
            args: &[],
            measure: vec![target.clone()],
            ready_check: None,
        };
        let s = status(&c, home.path());
        assert!(s.available);
        assert!(s.size.unwrap() >= 64_000);
        let r = run(&c, home.path(), false).unwrap();
        assert!(r.success);
        assert_eq!(r.freed, Some(0), "nothing was removed");
        assert!(target.join("blob").exists());
    }

    #[test]
    fn dry_run_does_not_execute() {
        let home = tempfile::tempdir().unwrap();
        let marker = home.path().join("marker");
        let c = ToolCleaner {
            id: "touch",
            title: "Touch",
            description: "",
            tool: "touch",
            args: &[],
            measure: vec![],
            ready_check: None,
        };
        let r = run(&c, home.path(), true).unwrap();
        assert!(r.simulated);
        assert!(!marker.exists());
    }

    #[test]
    fn failing_ready_check_marks_unavailable() {
        let home = tempfile::tempdir().unwrap();
        let c = ToolCleaner {
            id: "f",
            title: "Daemon thing",
            description: "",
            tool: "false",
            args: &[],
            measure: vec![],
            ready_check: Some(&[]),
        };
        let s = status(&c, home.path());
        assert!(!s.available);
        assert!(s.unavailable_reason.unwrap().contains("not running"));
    }

    #[test]
    fn dev_paths_lists_existing_folders_with_sizes() {
        let home = tempfile::tempdir().unwrap();
        let gradle = home.path().join(".gradle/caches/modules");
        std::fs::create_dir_all(&gradle).unwrap();
        std::fs::write(gradle.join("a.jar"), vec![0u8; 10_000]).unwrap();
        let avd = home.path().join(".android/avd/Pixel_7a.avd");
        std::fs::create_dir_all(&avd).unwrap();
        std::fs::write(avd.join("userdata.img"), vec![0u8; 20_000]).unwrap();
        std::fs::write(home.path().join(".android/avd/Pixel_7a.ini"), b"x").unwrap();
        let found = dev_paths(home.path());
        let titles: Vec<&str> = found.iter().map(|d| d.title.as_str()).collect();
        assert_eq!(titles, ["Gradle caches", "Android emulator Pixel_7a"]);
        assert!(found.iter().all(|d| d.size > 0));
    }

    #[test]
    fn timeout_stops_long_commands() {
        let err = run_with_timeout(Path::new("/bin/sleep"), &["5"], Duration::from_millis(200))
            .unwrap_err();
        assert!(err.to_string().contains("did not finish"));
    }
}
