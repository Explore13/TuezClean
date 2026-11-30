//! Scanner tests. All run on temporary fixture trees; nothing outside them is touched.

use super::*;
use std::fs::{self, File};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::process::Command;

#[derive(Default)]
struct CollectSink(Mutex<Vec<EntryRecord>>);

impl RecordSink for CollectSink {
    fn send(&self, batch: Vec<EntryRecord>) -> bool {
        self.0.lock().unwrap().extend(batch);
        true
    }
}

impl CollectSink {
    fn records(self) -> Vec<EntryRecord> {
        self.0.into_inner().unwrap()
    }
}

fn write_file(path: &Path, bytes: usize) {
    fs::write(path, vec![7u8; bytes]).unwrap();
}

/// A small tree with varied sizes and nesting.
fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("a/b/c")).unwrap();
    fs::create_dir_all(root.join("empty")).unwrap();
    write_file(&root.join("top.bin"), 300_000);
    write_file(&root.join("a/one.txt"), 10);
    write_file(&root.join("a/b/two.bin"), 70_000);
    write_file(&root.join("a/b/c/three.bin"), 1_500_000);
    dir
}

fn du_bytes(path: &Path) -> u64 {
    // -k: 1024-byte blocks, -x: stay on one file system (same rule as the scanner).
    let out = Command::new("du").arg("-skx").arg(path).output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    text.split_whitespace()
        .next()
        .unwrap()
        .parse::<u64>()
        .unwrap()
        * 1024
}

fn scan_collect(root: &Path) -> (Totals, Vec<EntryRecord>, ScanProgress) {
    let progress = ScanProgress::default();
    let sink = CollectSink::default();
    let totals = scan(root, &progress, &sink).unwrap();
    (totals, sink.records(), progress)
}

#[test]
fn total_matches_du_within_one_percent() {
    let dir = fixture();
    let (totals, _, _) = scan_collect(dir.path());
    let du = du_bytes(dir.path());
    let diff = totals.size.abs_diff(du);
    assert!(
        diff <= du / 100 + 4096,
        "scanner {} vs du {du} (diff {diff})",
        totals.size
    );
}

#[test]
fn counts_files_and_logical_bytes() {
    let dir = fixture();
    let (totals, records, progress) = scan_collect(dir.path());
    assert_eq!(totals.file_count, 4);
    assert_eq!(totals.logical_size, 300_000 + 10 + 70_000 + 1_500_000);
    assert_eq!(progress.errors(), 0);
    // root + a + b + c + empty
    assert_eq!(records.iter().filter(|r| r.is_dir).count(), 5);
}

#[test]
fn ids_are_unique_and_parents_exist() {
    let dir = fixture();
    let (_, records, _) = scan_collect(dir.path());
    let ids: HashSet<u64> = records.iter().map(|r| r.id).collect();
    assert_eq!(ids.len(), records.len(), "duplicate ids");
    let dir_ids: HashSet<u64> = records.iter().filter(|r| r.is_dir).map(|r| r.id).collect();
    for r in &records {
        match r.parent_id {
            None => assert_eq!(r.id, ROOT_ID),
            Some(p) => assert!(dir_ids.contains(&p), "parent {p} of {:?} missing", r.name),
        }
    }
}

#[test]
fn folder_totals_include_nested_content() {
    let dir = fixture();
    let (_, records, _) = scan_collect(dir.path());
    let a = records.iter().find(|r| r.name == "a").unwrap();
    assert_eq!(a.file_count, 3);
    assert_eq!(a.logical_size, 10 + 70_000 + 1_500_000);
    let empty = records.iter().find(|r| r.name == "empty").unwrap();
    assert_eq!(empty.file_count, 0);
}

#[test]
fn symlinks_are_not_followed() {
    let outside = tempfile::tempdir().unwrap();
    write_file(&outside.path().join("huge.bin"), 5_000_000);
    let dir = fixture();
    symlink(outside.path(), dir.path().join("link-to-outside")).unwrap();
    symlink(dir.path(), dir.path().join("a/loop")).unwrap();

    let (totals, records, _) = scan_collect(dir.path());
    assert!(totals.logical_size < 5_000_000, "followed a symlink");
    let link = records
        .iter()
        .find(|r| r.name == "link-to-outside")
        .unwrap();
    assert!(
        !link.is_dir,
        "symlink must be recorded as a link, not a folder"
    );
}

#[test]
fn hard_links_are_counted_once() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original.bin");
    write_file(&original, 400_000);
    fs::hard_link(&original, dir.path().join("second-name.bin")).unwrap();

    let (totals, records, _) = scan_collect(dir.path());
    let sized: Vec<_> = records.iter().filter(|r| !r.is_dir && r.size > 0).collect();
    assert_eq!(sized.len(), 1, "hard link counted twice");
    assert_eq!(totals.file_count, 2);
    let du = du_bytes(dir.path());
    assert!(totals.size.abs_diff(du) <= du / 100 + 4096);
}

#[test]
fn sparse_files_report_allocated_not_logical_size() {
    let dir = tempfile::tempdir().unwrap();
    let file = File::create(dir.path().join("sparse.img")).unwrap();
    file.set_len(200 * 1024 * 1024).unwrap();
    drop(file);
    let (_, records, _) = scan_collect(dir.path());
    let sparse = records.iter().find(|r| r.name == "sparse.img").unwrap();
    assert_eq!(sparse.logical_size, 200 * 1024 * 1024);
    assert!(sparse.size < 1024 * 1024, "allocated {}", sparse.size);
}

/// Restores permissions on drop so the temp dir can always be cleaned up.
struct RestorePerms(PathBuf);
impl Drop for RestorePerms {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

#[test]
fn unreadable_folders_are_flagged_and_scan_continues() {
    let dir = fixture();
    let locked = dir.path().join("locked");
    fs::create_dir(&locked).unwrap();
    write_file(&locked.join("secret.bin"), 100_000);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let _restore = RestorePerms(locked);

    let (totals, records, progress) = scan_collect(dir.path());
    assert_eq!(progress.errors(), 1);
    let locked = records.iter().find(|r| r.name == "locked").unwrap();
    assert_eq!(locked.flags & FLAG_UNREADABLE, FLAG_UNREADABLE);
    assert_eq!(totals.file_count, 4, "other files still counted");
}

#[test]
fn cancelled_scan_stops_early() {
    let dir = fixture();
    let progress = ScanProgress::default();
    progress.cancel();
    let sink = CollectSink::default();
    let totals = scan(dir.path(), &progress, &sink).unwrap();
    assert!(progress.is_cancelled());
    assert!(totals.file_count < 4);
}

#[test]
fn sink_closing_cancels_the_scan() {
    struct ClosedSink;
    impl RecordSink for ClosedSink {
        fn send(&self, _: Vec<EntryRecord>) -> bool {
            false
        }
    }
    let dir = fixture();
    let progress = ScanProgress::default();
    scan(dir.path(), &progress, &ClosedSink).unwrap();
    assert!(progress.is_cancelled());
}

#[test]
fn root_must_be_a_directory() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("f");
    write_file(&file, 1);
    let progress = ScanProgress::default();
    assert!(matches!(
        scan(&file, &progress, &CollectSink::default()),
        Err(ScanError::NotADirectory(_))
    ));
    assert!(matches!(
        scan(
            &dir.path().join("missing"),
            &progress,
            &CollectSink::default()
        ),
        Err(ScanError::Root { .. })
    ));
}

#[test]
fn cache_folders_are_measured_but_contents_not_stored() {
    let dir = fixture();
    let nm = dir.path().join("a/node_modules");
    fs::create_dir_all(nm.join("pkg/node_modules/inner")).unwrap();
    write_file(&nm.join("pkg/index.js"), 200_000);
    write_file(&nm.join("pkg/node_modules/inner/lib.js"), 100_000);

    let (totals, records, _) = scan_collect(dir.path());

    // Totals still include everything inside node_modules.
    assert_eq!(totals.file_count, 6);
    assert_eq!(
        totals.logical_size,
        300_000 + 10 + 70_000 + 1_500_000 + 200_000 + 100_000
    );

    // The folder itself is stored, flagged, with full totals.
    let nm_record = records.iter().find(|r| r.name == "node_modules").unwrap();
    assert_eq!(nm_record.flags & FLAG_SUMMARIZED, FLAG_SUMMARIZED);
    assert_eq!(nm_record.file_count, 2);
    assert_eq!(nm_record.logical_size, 300_000);

    // Nothing inside it is stored: no rows with it as parent, no nested names.
    assert!(records.iter().all(|r| r.parent_id != Some(nm_record.id)));
    for hidden in ["pkg", "index.js", "inner", "lib.js"] {
        assert!(
            records.iter().all(|r| r.name != hidden),
            "{hidden} should not be stored"
        );
    }
    // Only one node_modules row: the nested one is hidden too.
    assert_eq!(
        records.iter().filter(|r| r.name == "node_modules").count(),
        1
    );

    // The parent folder total still includes the cache.
    let a = records.iter().find(|r| r.name == "a").unwrap();
    assert_eq!(a.file_count, 5);
}

#[test]
fn summarized_folder_names_are_exact_matches() {
    use std::ffi::OsStr;
    for name in [
        "node_modules",
        ".turbo",
        ".next",
        "DerivedData",
        "Pods",
        "__pycache__",
        ".venv",
    ] {
        assert!(is_summarized_folder(OsStr::new(name)), "{name}");
    }
    for name in [
        "node_modules_backup",
        "Next",
        "my.turbo",
        "src",
        "Documents",
    ] {
        assert!(!is_summarized_folder(OsStr::new(name)), "{name}");
    }
}
