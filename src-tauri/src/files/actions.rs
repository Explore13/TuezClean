//! Non-destructive actions on a path: open, reveal, Terminal, Quick Look.
//! Every path is validated first; arguments go straight to the process (no shell).

use std::path::Path;
use std::process::{Command, Stdio};

use crate::error::{AppError, AppResult};

const OPEN: &str = "/usr/bin/open";
const QLMANAGE: &str = "/usr/bin/qlmanage";

fn run_open(args: &[&std::ffi::OsStr]) -> AppResult<()> {
    let status = Command::new(OPEN).args(args).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(AppError::Open(status.to_string()))
    }
}

/// Open with the default app (a folder opens in Finder).
pub fn open(path: &Path) -> AppResult<()> {
    run_open(&[path.as_os_str()])
}

/// Select the item in a Finder window.
pub fn reveal(path: &Path) -> AppResult<()> {
    run_open(&["-R".as_ref(), path.as_os_str()])
}

/// Open Terminal in the folder (or the file's folder).
pub fn open_in_terminal(path: &Path) -> AppResult<()> {
    let dir = if path.is_dir() {
        path
    } else {
        path.parent()
            .ok_or_else(|| AppError::InvalidPath(path.display().to_string()))?
    };
    run_open(&["-a".as_ref(), "Terminal".as_ref(), dir.as_os_str()])
}

/// Show a Quick Look preview window. Detached: the preview stays open on its own.
pub fn quick_look(path: &Path) -> AppResult<()> {
    Command::new(QLMANAGE)
        .arg("-p")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}
