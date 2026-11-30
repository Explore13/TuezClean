//! Organizer tests on a temp "home". Only suggestions are produced; nothing is moved.

use super::*;
use crate::platform::firmlinks::DisplayPaths;
use crate::safety::RuntimeProbe;
use crate::scan_job::run_scan;
use crate::scanner::ScanProgress;
use std::process::Command;

struct NoProbe;
impl RuntimeProbe for NoProbe {
    fn running_under(&self, _: &Path) -> std::io::Result<bool> {
        Ok(false)
    }
    fn open_files_under(&self, _: &Path, _: bool) -> std::io::Result<bool> {
        Ok(false)
    }
}

fn write(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"data").unwrap();
}

/// Make a fixture file old (mtime 2020). Birth time cannot be set, so tests pass `now` far ahead.
fn age(path: &Path) {
    assert!(
        Command::new("touch")
            .args(["-t", "202001010000"])
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn guard(home: &Path) -> Guard {
    Guard::new(
        home,
        DisplayPaths::identity(),
        vec![],
        vec![],
        Box::new(NoProbe),
    )
}

#[test]
fn proposes_type_folders_for_old_loose_files_only() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("me");
    let dl = home.join("Downloads");
    for f in [
        "Setup.dmg",
        "photo.HEIC",
        "invoice.pdf",
        "song.mp3",
        "backup.zip",
        "weird.xyz",
        ".hidden",
        ".env",
    ] {
        write(&dl.join(f));
    }
    fs::create_dir_all(dl.join("Some Folder")).unwrap();
    fs::create_dir_all(dl.join("Tool.app")).unwrap();
    write(&dl.join("Images/photo.HEIC")); // name already taken in target
    let later = now() + 30 * 86_400; // everything counts as older than 7 days
    let moves = tidy_moves(&dl, &guard(&home), later);
    let pairs: Vec<(String, String)> = moves
        .iter()
        .map(|m| {
            (
                m.name.clone(),
                m.to.strip_prefix(&*dl.to_string_lossy())
                    .unwrap_or(&m.to)
                    .to_owned(),
            )
        })
        .collect();
    assert!(pairs.contains(&("Setup.dmg".into(), "/Installers/Setup.dmg".into())));
    assert!(pairs.contains(&("invoice.pdf".into(), "/Documents/invoice.pdf".into())));
    assert!(pairs.contains(&("song.mp3".into(), "/Audio/song.mp3".into())));
    assert!(pairs.contains(&("backup.zip".into(), "/Archives/backup.zip".into())));
    assert!(pairs.contains(&("weird.xyz".into(), "/Other/weird.xyz".into())));
    assert!(
        pairs.contains(&("photo.HEIC".into(), "/Images/photo (2).HEIC".into())),
        "{pairs:?}"
    );
    // Hidden files, .env, folders and app bundles are not moved.
    assert_eq!(moves.len(), 6);
}

#[test]
fn recent_files_stay() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("me");
    write(&home.join("Downloads/new.pdf"));
    write(&home.join("Downloads/old.pdf"));
    age(&home.join("Downloads/old.pdf"));
    // On macOS, setting an older modification date also moves the creation date back,
    // so old.pdf really is old; new.pdf was just created and stays.
    let moves = tidy_moves(&home.join("Downloads"), &guard(&home), now());
    let names: Vec<&str> = moves.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["old.pdf"]);
}

#[test]
fn free_name_never_collides() {
    let tmp = tempfile::tempdir().unwrap();
    write(&tmp.path().join("a.pdf"));
    write(&tmp.path().join("a (2).pdf"));
    let mut taken = HashSet::new();
    taken.insert(tmp.path().join("a (3).pdf"));
    assert_eq!(
        free_name(tmp.path(), "a.pdf", &taken),
        tmp.path().join("a (4).pdf")
    );
    assert_eq!(
        free_name(tmp.path(), "b.pdf", &taken),
        tmp.path().join("b.pdf")
    );
    write(&tmp.path().join("noext"));
    assert_eq!(
        free_name(tmp.path(), "noext", &HashSet::new()),
        tmp.path().join("noext (2)")
    );
}

#[test]
fn empty_folders_are_top_most_and_safe() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("me");
    fs::create_dir_all(home.join("Documents/old/empty/deeper")).unwrap();
    write(&home.join("Documents/old/.DS_Store"));
    fs::create_dir_all(home.join("Library/Empty")).unwrap();
    fs::create_dir_all(home.join(".config/emptytool")).unwrap();
    fs::create_dir_all(home.join("Projects/app/.git")).unwrap();
    fs::create_dir_all(home.join("Projects/app/src/empty")).unwrap();
    write(&home.join("Projects/app/README.md"));
    let data = tmp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let index_path = data.join("i.sqlite");
    run_scan(&home, "Home", &index_path, &ScanProgress::default()).unwrap();
    let index = IndexReader::open(&index_path, DisplayPaths::identity())
        .unwrap()
        .unwrap();
    let found = empty_folders(&index, &guard(&home), &home).unwrap();
    assert_eq!(
        found,
        [home.join("Documents/old").to_string_lossy().into_owned()],
        "{found:?}"
    );
}

#[test]
fn lists_projects_outside_workspace_without_moving() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("me");
    fs::create_dir_all(home.join("Workspace")).unwrap();
    fs::create_dir_all(home.join("Desktop/old-site/.git")).unwrap();
    fs::create_dir_all(home.join("Documents/school/thesis/.git")).unwrap();
    fs::create_dir_all(home.join("Documents/school/thesis/sub/.git")).unwrap();
    let found = outside_projects(&home);
    assert_eq!(
        found,
        [
            home.join("Desktop/old-site").to_string_lossy().into_owned(),
            home.join("Documents/school/thesis")
                .to_string_lossy()
                .into_owned(),
        ]
    );
    fs::remove_dir(home.join("Workspace")).unwrap();
    assert!(
        outside_projects(&home).is_empty(),
        "no Workspace folder: nothing to suggest"
    );
}

#[test]
fn finds_deeply_nested_single_folder_chains() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("me");
    fs::create_dir_all(home.join("Documents/a/b/c/d/e")).unwrap();
    write(&home.join("Documents/a/b/c/d/e/file.txt"));
    fs::create_dir_all(home.join("Documents/shallow/x")).unwrap();
    let found = deep_nesting(&home);
    assert_eq!(found.len(), 1);
    assert!(found[0].path.ends_with("Documents/a"));
    assert_eq!(found[0].depth, 4);
}
