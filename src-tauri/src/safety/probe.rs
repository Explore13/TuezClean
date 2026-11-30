//! Runtime checks: is an app running from a folder, is a file open. Injected so tests can fake them.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub trait RuntimeProbe: Send + Sync {
    /// True if a running process's executable is inside `dir`.
    fn running_under(&self, dir: &Path) -> std::io::Result<bool>;
    /// True if any process has `path` (or, for folders, anything inside it) open.
    fn open_files_under(&self, path: &Path, is_dir: bool) -> std::io::Result<bool>;

    /// One snapshot for checking many paths (a delete with many items). The default asks the
    /// probe per path; `SystemProbe` runs `ps` and `lsof` once and answers from memory.
    fn snapshot(&self) -> std::io::Result<Box<dyn RuntimeSnapshot + '_>> {
        Ok(Box::new(PerPath(self)))
    }
}

/// Answers runtime questions for many paths, from one point in time.
pub trait RuntimeSnapshot: Sync {
    fn running_under(&self, path: &Path) -> std::io::Result<bool>;
    fn open_files_under(&self, path: &Path, is_dir: bool) -> std::io::Result<bool>;
}

struct PerPath<'a, P: RuntimeProbe + ?Sized>(&'a P);

impl<P: RuntimeProbe + ?Sized> RuntimeSnapshot for PerPath<'_, P> {
    fn running_under(&self, path: &Path) -> std::io::Result<bool> {
        self.0.running_under(path)
    }
    fn open_files_under(&self, path: &Path, is_dir: bool) -> std::io::Result<bool> {
        self.0.open_files_under(path, is_dir)
    }
}

const DATA_VOLUME: &str = "/System/Volumes/Data";

/// Every spelling of a path the system may report: as given, fully resolved
/// (/var → /private/var), and with or without the Data-volume prefix (firmlinks).
fn path_forms(path: &Path) -> Vec<PathBuf> {
    let mut base = vec![path.to_path_buf()];
    if let Ok(real) = std::fs::canonicalize(path)
        && real != path
    {
        base.push(real);
    }
    let mut forms = Vec::new();
    for p in base {
        if let Ok(rest) = p.strip_prefix(DATA_VOLUME) {
            forms.push(Path::new("/").join(rest));
        } else if let Ok(rest) = p.strip_prefix("/") {
            forms.push(Path::new(DATA_VOLUME).join(rest));
        }
        forms.push(p);
    }
    forms
}

/// `ps` and `lsof` output captured once.
pub struct SystemSnapshot {
    executables: Vec<PathBuf>,
    open: Vec<PathBuf>,
}

impl SystemSnapshot {
    fn any_inside(list: &[PathBuf], path: &Path) -> bool {
        let forms = path_forms(path);
        list.iter().any(|p| forms.iter().any(|f| p.starts_with(f)))
    }
}

impl RuntimeSnapshot for SystemSnapshot {
    fn running_under(&self, path: &Path) -> std::io::Result<bool> {
        Ok(Self::any_inside(&self.executables, path))
    }
    fn open_files_under(&self, path: &Path, _is_dir: bool) -> std::io::Result<bool> {
        Ok(Self::any_inside(&self.open, path))
    }
}

/// Run a command with a timeout and return its stdout.
fn run_capture(mut cmd: Command, timeout: Duration) -> std::io::Result<(Option<i32>, String)> {
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("no output"))?;
    // Read concurrently: lsof output can exceed the pipe buffer.
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        stdout.read_to_string(&mut out).map(|_| out)
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "timed out",
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let out = reader
        .join()
        .map_err(|_| std::io::Error::other("reader failed"))??;
    Ok((status.code(), out))
}

/// Real checks using the built-in `ps` and `lsof`.
pub struct SystemProbe;

/// Longest time allowed for `lsof`; if exceeded the item is treated as "cannot verify".
const LSOF_TIMEOUT: Duration = Duration::from_secs(20);

impl RuntimeProbe for SystemProbe {
    fn snapshot(&self) -> std::io::Result<Box<dyn RuntimeSnapshot + '_>> {
        let mut ps = Command::new("/bin/ps");
        ps.args(["-axo", "comm="]);
        let (code, out) = run_capture(ps, LSOF_TIMEOUT)?;
        if code != Some(0) {
            return Err(std::io::Error::other("ps failed"));
        }
        let executables = out.lines().map(|l| PathBuf::from(l.trim())).collect();
        // Every open file of this user's processes, one line per file ("n/path").
        let mut lsof = Command::new("/usr/sbin/lsof");
        lsof.args(["-n", "-P", "-w", "-F", "n"]);
        let (code, out) = run_capture(lsof, LSOF_TIMEOUT)?;
        if !matches!(code, Some(0 | 1)) {
            return Err(std::io::Error::other("lsof failed"));
        }
        let open = out
            .lines()
            .filter_map(|l| l.strip_prefix('n'))
            .filter(|n| n.starts_with('/'))
            .map(PathBuf::from)
            .collect();
        Ok(Box::new(SystemSnapshot { executables, open }))
    }

    fn running_under(&self, dir: &Path) -> std::io::Result<bool> {
        let out = Command::new("/bin/ps").args(["-axo", "comm="]).output()?;
        if !out.status.success() {
            return Err(std::io::Error::other("ps failed"));
        }
        let text = String::from_utf8_lossy(&out.stdout);
        Ok(text
            .lines()
            .any(|exe| Path::new(exe.trim()).starts_with(dir)))
    }

    fn open_files_under(&self, path: &Path, is_dir: bool) -> std::io::Result<bool> {
        let mut cmd = Command::new("/usr/sbin/lsof");
        cmd.arg("-t");
        if is_dir {
            // `+D` matches by path text: resolve symlinked parents (/var → /private/var) first.
            let real = std::fs::canonicalize(path)?;
            cmd.arg("+D").arg(real);
        } else {
            cmd.arg("--").arg(path);
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = cmd.spawn()?;
        let deadline = Instant::now() + LSOF_TIMEOUT;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "lsof timed out",
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let mut out = String::new();
        if let Some(mut stdout) = child.stdout.take() {
            stdout.read_to_string(&mut out)?;
        }
        // Any PID printed means something is open. lsof's exit code is unreliable here:
        // with +D it can exit 1 even after printing PIDs, and it exits 1 when nothing matches.
        if !out.trim().is_empty() {
            return Ok(true);
        }
        match status.code() {
            Some(0 | 1) => Ok(false),
            _ => Err(std::io::Error::other("lsof failed")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_an_open_file_and_a_closed_one() {
        let dir = tempfile::tempdir().unwrap();
        let open_path = dir.path().join("held.txt");
        let closed_path = dir.path().join("closed.txt");
        std::fs::write(&closed_path, b"x").unwrap();
        let _held = std::fs::File::create(&open_path).unwrap();
        let probe = SystemProbe;
        assert!(probe.open_files_under(&open_path, false).unwrap());
        assert!(!probe.open_files_under(&closed_path, false).unwrap());
        assert!(probe.open_files_under(dir.path(), true).unwrap());
    }

    #[test]
    fn snapshot_sees_open_files_through_symlinked_paths() {
        // tempdir is under /var (a symlink to /private/var): the snapshot must still match.
        let dir = tempfile::tempdir().unwrap();
        let held = dir.path().join("held.txt");
        let closed = dir.path().join("closed.txt");
        std::fs::write(&closed, b"x").unwrap();
        let _handle = std::fs::File::create(&held).unwrap();
        let snap = SystemProbe.snapshot().unwrap();
        assert!(snap.open_files_under(&held, false).unwrap());
        assert!(snap.open_files_under(dir.path(), true).unwrap());
        assert!(!snap.open_files_under(&closed, false).unwrap());
        let exe = std::env::current_exe().unwrap();
        assert!(snap.running_under(exe.parent().unwrap()).unwrap());
        assert!(!snap.running_under(&closed).unwrap());
    }

    #[test]
    fn path_forms_cover_firmlinks() {
        let forms = path_forms(Path::new("/Users/me/x"));
        assert!(forms.contains(&PathBuf::from("/System/Volumes/Data/Users/me/x")));
        let forms = path_forms(Path::new("/System/Volumes/Data/Users/me/x"));
        assert!(forms.contains(&PathBuf::from("/Users/me/x")));
    }

    #[test]
    fn running_check_sees_this_test_binary() {
        let exe = std::env::current_exe().unwrap();
        let probe = SystemProbe;
        assert!(probe.running_under(exe.parent().unwrap()).unwrap());
        let empty = tempfile::tempdir().unwrap();
        assert!(!probe.running_under(empty.path()).unwrap());
    }
}
