//! Guard tests on a fake home folder inside a temp dir. Nothing real is touched or deleted.

use super::*;
use std::os::unix::fs::symlink;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
struct FakeProbe {
    running: AtomicBool,
    open: AtomicBool,
    fail: AtomicBool,
}

impl RuntimeProbe for std::sync::Arc<FakeProbe> {
    fn running_under(&self, _dir: &Path) -> std::io::Result<bool> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("probe failed"));
        }
        Ok(self.running.load(Ordering::SeqCst))
    }
    fn open_files_under(&self, _path: &Path, _is_dir: bool) -> std::io::Result<bool> {
        Ok(self.open.load(Ordering::SeqCst))
    }
}

struct Env {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    data: PathBuf,
    probe: std::sync::Arc<FakeProbe>,
    guard: Guard,
}

fn touch(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"x").unwrap();
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("me");
    for dir in [
        "Documents",
        "Downloads",
        "Desktop",
        "Library/Caches/app",
        ".ssh",
        ".config/gcloud",
        "Library/Mail/V10",
        "Pictures/Photos Library.photoslibrary/originals",
        "Library/CloudStorage/GoogleDrive-a/My Drive",
        "Code/proj/src",
        "Code/proj/.git",
        "Code/proj/node_modules/pkg/.git",
        "Code/proj/target/debug",
        "Code/plain",
        "Projects/locked",
        "data",
        "Archive/Old Photos.photoslibrary/db",
    ] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }
    touch(&home.join(".ssh/id_ed25519"));
    touch(&home.join("Code/proj/src/main.rs"));
    touch(&home.join("Code/proj/node_modules/pkg/.env.example"));
    touch(&home.join("Code/proj/target/debug/app"));
    touch(&home.join("Code/plain/.env"));
    touch(&home.join("Downloads/Setup.dmg"));
    touch(&home.join("Library/Caches/app/blob"));
    let data = home.join("data");
    let probe = std::sync::Arc::new(FakeProbe::default());
    let guard = Guard::new(
        &home,
        DisplayPaths::identity(),
        vec![data.clone()],
        vec![home.join("Projects/locked")],
        Box::new(std::sync::Arc::clone(&probe)),
    );
    Env {
        _tmp: tmp,
        home,
        data,
        probe,
        guard,
    }
}

fn protection(e: &Env, rel: &str) -> Option<Protection> {
    e.guard.check(&e.home.join(rel)).err().map(|b| b.protection)
}

#[test]
fn allows_ordinary_cleanup_targets() {
    let e = env();
    for ok in [
        "Downloads/Setup.dmg",
        "Library/Caches/app",
        "Code/proj/node_modules",
        "Code/proj/target",
        "Code/proj/target/debug/app",
    ] {
        assert_eq!(protection(&e, ok), None, "{ok} should be deletable");
    }
}

#[test]
fn blocks_root_and_user_root_folders() {
    let e = env();
    for rel in ["", "Documents", "Downloads", "Desktop", "Library"] {
        assert_eq!(
            protection(&e, rel),
            Some(Protection::UserRootFolder),
            "{rel:?}"
        );
    }
    for abs in ["/", "/Users", "/Applications"] {
        assert_eq!(
            e.guard
                .check_static(Path::new(abs))
                .err()
                .map(|b| b.protection),
            Some(Protection::UserRootFolder),
            "{abs}"
        );
    }
    // Anything above the home folder.
    assert_eq!(
        e.guard
            .check_static(e.home.parent().unwrap())
            .err()
            .map(|b| b.protection),
        Some(Protection::UserRootFolder)
    );
}

#[test]
fn blocks_system_locations() {
    let e = env();
    for abs in [
        "/System/Library/CoreServices",
        "/usr/bin/ls",
        "/private/etc/hosts",
        "/Library/Preferences/x",
    ] {
        assert_eq!(
            e.guard
                .check_static(Path::new(abs))
                .err()
                .map(|b| b.protection),
            Some(Protection::System),
            "{abs}"
        );
    }
}

#[test]
fn blocks_secrets_and_their_parents() {
    let e = env();
    assert_eq!(protection(&e, ".ssh/id_ed25519"), Some(Protection::Secrets));
    assert_eq!(protection(&e, ".ssh"), Some(Protection::Secrets));
    // ~/.config contains ~/.config/gcloud.
    assert_eq!(protection(&e, ".config"), Some(Protection::Secrets));
    assert_eq!(protection(&e, "Code/plain/.env"), Some(Protection::Secrets));
    // A folder holding a .env file.
    assert_eq!(protection(&e, "Code/plain"), Some(Protection::Secrets));
}

#[test]
fn blocks_personal_libraries_and_cloud_folders() {
    let e = env();
    assert_eq!(
        protection(&e, "Library/Mail"),
        Some(Protection::PersonalLibrary)
    );
    assert_eq!(
        protection(&e, "Library/Mail/V10"),
        Some(Protection::PersonalLibrary)
    );
    assert_eq!(
        protection(&e, "Pictures/Photos Library.photoslibrary/originals"),
        Some(Protection::PersonalLibrary)
    );
    // Pictures is a main folder; a normal folder holding a Photos library is protected by its contents.
    assert_eq!(protection(&e, "Pictures"), Some(Protection::UserRootFolder));
    assert_eq!(protection(&e, "Archive"), Some(Protection::PersonalLibrary));
    assert_eq!(
        protection(&e, "Library/CloudStorage/GoogleDrive-a/My Drive"),
        Some(Protection::CloudFolder)
    );
}

#[test]
fn blocks_source_code_but_not_project_caches() {
    let e = env();
    assert_eq!(protection(&e, "Code/proj"), Some(Protection::SourceCode));
    assert_eq!(
        protection(&e, "Code/proj/src/main.rs"),
        Some(Protection::SourceCode)
    );
    assert_eq!(
        protection(&e, "Code/proj/src"),
        Some(Protection::SourceCode)
    );
    // Parent of a project (it also holds a .env, so either reason may be reported first).
    assert!(matches!(
        protection(&e, "Code"),
        Some(Protection::SourceCode | Protection::Secrets)
    ));
    // Packages inside node_modules may have .git and .env files; the cache is still deletable.
    assert_eq!(protection(&e, "Code/proj/node_modules"), None);
    assert_eq!(protection(&e, "Code/proj/node_modules/pkg"), None);
    assert_eq!(
        protection(&e, "Code/proj/node_modules/pkg/.env.example"),
        None
    );
}

#[test]
fn blocks_diskpilot_and_user_protected_paths() {
    let e = env();
    assert_eq!(
        e.guard.check(&e.data).err().map(|b| b.protection),
        Some(Protection::DiskPilot)
    );
    assert_eq!(
        protection(&e, "Projects/locked"),
        Some(Protection::UserProtected)
    );
    assert_eq!(protection(&e, "Projects"), Some(Protection::UserProtected));
}

#[test]
fn blocks_missing_and_unclean_paths() {
    let e = env();
    assert_eq!(
        protection(&e, "Downloads/gone.zip"),
        Some(Protection::Missing)
    );
    assert_eq!(
        e.guard
            .check(Path::new("relative/x"))
            .err()
            .map(|b| b.protection),
        Some(Protection::InvalidPath)
    );
    assert_eq!(
        e.guard
            .check(&e.home.join("Downloads/../.ssh"))
            .err()
            .map(|b| b.protection),
        Some(Protection::InvalidPath)
    );
}

#[test]
fn blocks_items_in_use_or_running_or_unverifiable() {
    let e = env();
    e.probe.open.store(true, Ordering::SeqCst);
    assert_eq!(
        protection(&e, "Downloads/Setup.dmg"),
        Some(Protection::InUse)
    );
    e.probe.open.store(false, Ordering::SeqCst);
    e.probe.running.store(true, Ordering::SeqCst);
    assert_eq!(
        protection(&e, "Library/Caches/app"),
        Some(Protection::RunningApp)
    );
    e.probe.running.store(false, Ordering::SeqCst);
    e.probe.fail.store(true, Ordering::SeqCst);
    assert_eq!(
        protection(&e, "Library/Caches/app"),
        Some(Protection::Unverifiable)
    );
}

#[test]
fn symlink_to_protected_place_can_be_removed_as_a_link() {
    let e = env();
    symlink(e.home.join(".ssh"), e.home.join("Downloads/ssh-link")).unwrap();
    // Removing the link removes only the link, never the target.
    assert_eq!(protection(&e, "Downloads/ssh-link"), None);
}

#[test]
fn reasons_are_plain_language() {
    let e = env();
    let blocked = e.guard.check(&e.home.join("Code/proj")).unwrap_err();
    assert!(
        blocked.reason.contains("code project"),
        "{}",
        blocked.reason
    );
    assert!(blocked.path.ends_with("Code/proj"));
}
