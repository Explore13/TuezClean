//! Live Recents: watch the home folder with FSEvents and signal when relevant files change.
//! Event driven (no polling). Bursts are debounced into one signal.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

use super::recents::is_noise;
use crate::error::{AppError, AppResult};

/// Quiet period after the last relevant change before signalling.
pub const DEBOUNCE: Duration = Duration::from_secs(3);

/// Keeps the watch alive; dropping it stops watching and ends the worker thread.
pub struct HomeWatch {
    _watcher: RecommendedWatcher,
}

/// True when any path in the event is a non-noise item under `home`.
pub fn is_relevant(event: &Event, home: &Path) -> bool {
    event.paths.iter().any(|p| {
        p.strip_prefix(home)
            .is_ok_and(|rel| !rel.as_os_str().is_empty() && !is_noise(rel, false))
    })
}

/// Start watching `home`. `on_change` runs on a worker thread after each debounced burst.
pub fn watch_home(
    home: PathBuf,
    debounce: Duration,
    on_change: impl Fn() + Send + 'static,
) -> AppResult<HomeWatch> {
    let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
    let mut watcher =
        notify::recommended_watcher(tx).map_err(|e| AppError::Watch(e.to_string()))?;
    watcher
        .watch(&home, RecursiveMode::Recursive)
        .map_err(|e| AppError::Watch(e.to_string()))?;

    std::thread::Builder::new()
        .name("tuezclean-recents-watch".into())
        .spawn(move || {
            // Ends when the watcher (sender) is dropped.
            while let Ok(first) = rx.recv() {
                let mut relevant = matches!(&first, Ok(e) if is_relevant(e, &home));
                // Absorb the rest of the burst.
                loop {
                    match rx.recv_timeout(debounce) {
                        Ok(next) => {
                            relevant |= matches!(&next, Ok(e) if is_relevant(e, &home));
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                if relevant {
                    on_change();
                }
            }
        })
        .map_err(|e| AppError::Watch(e.to_string()))?;

    Ok(HomeWatch { _watcher: watcher })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    fn event(paths: &[&Path]) -> Event {
        let mut e = Event::new(notify::EventKind::Any);
        for p in paths {
            e = e.add_path(p.to_path_buf());
        }
        e
    }

    #[test]
    fn relevance_ignores_noise_and_outside_paths() {
        let home = Path::new("/Users/me");
        assert!(is_relevant(
            &event(&[Path::new("/Users/me/Documents/a.pdf")]),
            home
        ));
        assert!(!is_relevant(
            &event(&[Path::new("/Users/me/proj/node_modules/x.js")]),
            home
        ));
        assert!(!is_relevant(
            &event(&[Path::new("/Users/me/Library/Caches/x")]),
            home
        ));
        assert!(!is_relevant(&event(&[Path::new("/tmp/x")]), home));
        assert!(!is_relevant(&event(&[home]), home));
    }

    #[test]
    fn signals_once_per_burst_of_real_changes() {
        let home = tempfile::tempdir().unwrap();
        // FSEvents reports canonical paths (/private/var/... for temp dirs).
        let root = home.path().canonicalize().unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        let _watch = watch_home(root.clone(), Duration::from_millis(300), move || {
            c.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        for i in 0..5 {
            std::fs::write(root.join(format!("f{i}.txt")), b"x").unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while count.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(count.load(Ordering::SeqCst) >= 1, "no change signalled");
        // Burst of 5 writes must not produce 5 signals.
        std::thread::sleep(Duration::from_millis(800));
        assert!(count.load(Ordering::SeqCst) <= 2);
    }
}
