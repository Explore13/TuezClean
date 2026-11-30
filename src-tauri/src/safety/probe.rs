//! Runtime checks: is an app running from a folder, is a file open. Injected so tests can fake them.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub trait RuntimeProbe: Send + Sync {
    /// True if a running process's executable is inside `dir`.
    fn running_under(&self, dir: &Path) -> std::io::Result<bool>;
    /// True if any process has `path` (or, for folders, anything inside it) open.
    fn open_files_under(&self, path: &Path, is_dir: bool) -> std::io::Result<bool>;
}

/// Real checks using the built-in `ps` and `lsof`.
pub struct SystemProbe;

/// Longest time allowed for `lsof`; if exceeded the item is treated as "cannot verify".
const LSOF_TIMEOUT: Duration = Duration::from_secs(20);

impl RuntimeProbe for SystemProbe {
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
    fn running_check_sees_this_test_binary() {
        let exe = std::env::current_exe().unwrap();
        let probe = SystemProbe;
        assert!(probe.running_under(exe.parent().unwrap()).unwrap());
        let empty = tempfile::tempdir().unwrap();
        assert!(!probe.running_under(empty.path()).unwrap());
    }
}
