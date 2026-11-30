//! End-to-end: scan a fixture tree into a real index, then query it.
//! Everything happens inside temporary folders.

use std::fs;
use std::path::Path;

use diskpilot_lib::testing::{
    DisplayPaths, IndexReader, ScanOutcome, ScanProgress, SearchQuery, like_pattern, run_scan,
};

fn write_file(path: &Path, bytes: usize) {
    fs::write(path, vec![1u8; bytes]).unwrap();
}

struct Fixture {
    _tree: tempfile::TempDir,
    _data: tempfile::TempDir,
    root: std::path::PathBuf,
    index: std::path::PathBuf,
}

fn scanned_fixture() -> Fixture {
    let tree = tempfile::tempdir().unwrap();
    let root = tree.path().to_path_buf();
    fs::create_dir_all(root.join("projects/app/vendor/pkg")).unwrap();
    fs::create_dir_all(root.join("photos")).unwrap();
    write_file(&root.join("projects/app/vendor/pkg/index.js"), 900_000);
    write_file(&root.join("projects/app/main.rs"), 2_000);
    write_file(&root.join("photos/big.jpg"), 3_000_000);
    write_file(&root.join("photos/small.jpg"), 50_000);
    write_file(&root.join("notes with spaces & ü.txt"), 1_234);
    fs::create_dir_all(root.join("projects/app/node_modules/dep")).unwrap();
    write_file(
        &root.join("projects/app/node_modules/dep/huge.js"),
        5_000_000,
    );

    let data = tempfile::tempdir().unwrap();
    let index = data.path().join("index.sqlite");
    let progress = ScanProgress::default();
    let outcome = run_scan(&root, "Fixture", &index, &progress).unwrap();
    assert_eq!(outcome, ScanOutcome::Completed);
    Fixture {
        _tree: tree,
        _data: data,
        root,
        index,
    }
}

fn reader(f: &Fixture) -> IndexReader {
    IndexReader::open(&f.index, DisplayPaths::identity())
        .unwrap()
        .expect("index exists")
}

#[test]
fn summary_reflects_the_scan() {
    let f = scanned_fixture();
    let summary = reader(&f).summary().unwrap();
    assert_eq!(summary.root_display, "Fixture");
    assert_eq!(summary.file_count, 6);
    assert_eq!(summary.error_count, 0);
    assert!(summary.finished_at >= summary.started_at);
    assert!(summary.total_size >= 3_000_000);
}

#[test]
fn children_are_sorted_largest_first_with_full_paths() {
    let f = scanned_fixture();
    let r = reader(&f);
    let root_id = r.summary().unwrap().root_id;
    let children = r.children(root_id, 100).unwrap();
    let names: Vec<&str> = children.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["projects", "photos", "notes with spaces & ü.txt"]);
    assert!(children.windows(2).all(|w| w[0].size >= w[1].size));
    let photos = &children[1];
    assert!(photos.is_dir);
    assert_eq!(photos.path, f.root.join("photos").to_string_lossy());
    assert_eq!(photos.file_count, 2);
}

#[test]
fn limit_is_respected() {
    let f = scanned_fixture();
    let r = reader(&f);
    let root_id = r.summary().unwrap().root_id;
    assert_eq!(r.children(root_id, 1).unwrap().len(), 1);
}

#[test]
fn real_path_rebuilds_exact_path_for_unusual_names() {
    let f = scanned_fixture();
    let r = reader(&f);
    let root_id = r.summary().unwrap().root_id;
    let notes = r
        .children(root_id, 100)
        .unwrap()
        .into_iter()
        .find(|c| c.name.starts_with("notes"))
        .unwrap();
    let real = r.real_path(notes.id).unwrap();
    assert_eq!(real, f.root.join("notes with spaces & ü.txt"));
    assert!(real.exists());
}

#[test]
fn largest_files_are_global_and_ordered() {
    let f = scanned_fixture();
    let files = reader(&f).largest_files(3).unwrap();
    let names: Vec<&str> = files.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["big.jpg", "index.js", "small.jpg"]);
    assert!(files.iter().all(|e| !e.is_dir));
    assert_eq!(
        files[1].path,
        f.root
            .join("projects/app/vendor/pkg/index.js")
            .to_string_lossy()
    );
}

#[test]
fn ancestors_run_from_root_to_entry() {
    let f = scanned_fixture();
    let r = reader(&f);
    let index_js = r.largest_files(2).unwrap().into_iter().nth(1).unwrap();
    let crumbs: Vec<String> = r
        .ancestors(index_js.id)
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(
        crumbs,
        ["Fixture", "projects", "app", "vendor", "pkg", "index.js"]
    );
}

#[test]
fn unknown_ids_are_errors() {
    let f = scanned_fixture();
    let r = reader(&f);
    assert!(r.entry(999_999).is_err());
    assert!(r.real_path(999_999).is_err());
}

#[test]
fn missing_index_opens_as_none() {
    let dir = tempfile::tempdir().unwrap();
    let opened =
        IndexReader::open(&dir.path().join("nope.sqlite"), DisplayPaths::identity()).unwrap();
    assert!(opened.is_none());
}

#[test]
fn rescan_replaces_index_atomically() {
    let f = scanned_fixture();
    write_file(&f.root.join("photos/new.jpg"), 10_000);
    let progress = ScanProgress::default();
    run_scan(&f.root, "Fixture", &f.index, &progress).unwrap();
    assert_eq!(reader(&f).summary().unwrap().file_count, 7);
    assert!(
        !f.index.with_extension("sqlite.tmp").exists(),
        "temp index left behind"
    );
}

#[test]
fn cancelled_scan_keeps_previous_index() {
    let f = scanned_fixture();
    write_file(&f.root.join("photos/new.jpg"), 10_000);
    let progress = ScanProgress::default();
    progress.cancel();
    let outcome = run_scan(&f.root, "Fixture", &f.index, &progress).unwrap();
    assert_eq!(outcome, ScanOutcome::Cancelled);
    assert_eq!(
        reader(&f).summary().unwrap().file_count,
        6,
        "old index must survive"
    );
    assert!(!f.index.with_extension("sqlite.tmp").exists());
}

#[test]
fn cache_folders_are_listed_with_totals_but_not_their_contents() {
    let f = scanned_fixture();
    let r = reader(&f);
    let root_id = r.summary().unwrap().root_id;
    let projects = r
        .children(root_id, 100)
        .unwrap()
        .into_iter()
        .find(|c| c.name == "projects")
        .unwrap();
    let app = r
        .children(projects.id, 100)
        .unwrap()
        .into_iter()
        .find(|c| c.name == "app")
        .unwrap();
    let nm = r
        .children(app.id, 100)
        .unwrap()
        .into_iter()
        .find(|c| c.name == "node_modules")
        .unwrap();
    assert!(nm.summarized);
    assert!(nm.is_dir);
    assert_eq!(nm.file_count, 1);
    assert!(nm.size >= 5_000_000);
    assert!(
        r.children(nm.id, 100).unwrap().is_empty(),
        "contents must not be stored"
    );
    // Files inside caches are not in the largest-files list either.
    assert!(
        r.largest_files(100)
            .unwrap()
            .iter()
            .all(|e| e.name != "huge.js")
    );
}

#[test]
fn finds_entries_by_path_and_lists_child_sizes() {
    let f = scanned_fixture();
    let r = reader(&f);
    let photos_id = r
        .find_by_path(&f.root.join("photos"))
        .unwrap()
        .expect("photos indexed");
    assert_eq!(r.entry(photos_id).unwrap().name, "photos");
    let stats = r.child_stats(photos_id).unwrap();
    assert_eq!(stats.len(), 2);
    assert!(stats[std::ffi::OsStr::new("big.jpg")].size >= 3_000_000);

    assert_eq!(
        r.find_by_path(&f.root).unwrap(),
        Some(r.summary().unwrap().root_id)
    );
    assert_eq!(r.find_by_path(&f.root.join("missing")).unwrap(), None);
    assert_eq!(r.find_by_path(Path::new("/somewhere/else")).unwrap(), None);
    // Inside a summarized cache folder: not indexed.
    assert_eq!(
        r.find_by_path(&f.root.join("projects/app/node_modules/dep"))
            .unwrap(),
        None
    );
}

#[test]
fn finds_files_by_size_and_duplicate_sizes() {
    let f = scanned_fixture();
    write_file(&f.root.join("photos/copy-of-small.jpg"), 50_000);
    let progress = ScanProgress::default();
    run_scan(&f.root, "Fixture", &f.index, &progress).unwrap();
    let r = reader(&f);
    let same = r.files_with_sizes(&[50_000]).unwrap();
    let mut names: Vec<&str> = same.iter().map(|e| e.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["copy-of-small.jpg", "small.jpg"]);
    assert_eq!(r.duplicate_sizes(1, 100).unwrap(), [50_000]);
    assert!(r.duplicate_sizes(60_000, 100).unwrap().is_empty());
    assert!(r.files_with_sizes(&[]).unwrap().is_empty());
}

#[test]
fn search_by_name_parts_wildcards_and_filters() {
    let f = scanned_fixture();
    let r = reader(&f);
    let q = |text: &str| SearchQuery {
        text: text.into(),
        limit: 100,
        ..SearchQuery::default()
    };
    let names = |q: SearchQuery| -> Vec<String> {
        let mut n: Vec<String> = r.search(&q).unwrap().into_iter().map(|e| e.name).collect();
        n.sort();
        n
    };
    assert_eq!(names(q("BIG")), ["big.jpg"]);
    assert_eq!(names(q("*.jpg")), ["big.jpg", "small.jpg"]);
    assert_eq!(names(q("notes spaces")), ["notes with spaces & ü.txt"]);
    assert!(names(q("photos")).is_empty(), "folders excluded by default");
    assert_eq!(
        names(SearchQuery {
            include_folders: true,
            ..q("photos")
        }),
        ["photos"]
    );
    assert_eq!(
        names(SearchQuery {
            min_size: Some(1_000_000),
            ..q("*.jpg")
        }),
        ["big.jpg"]
    );
    assert!(
        names(SearchQuery {
            modified_before: Some(0),
            ..q("*.jpg")
        })
        .is_empty()
    );
    // Cache contents are not indexed, so not searchable.
    assert!(names(q("huge.js")).is_empty());
    // Literal % and _ do not act as wildcards.
    assert!(names(q("%")).is_empty());
    assert_eq!(like_pattern("a_b"), "%a\\_b%");
    assert_eq!(like_pattern("*.psd"), "%.psd");
}

#[test]
fn lists_empty_folders() {
    let f = scanned_fixture();
    fs::create_dir_all(f.root.join("old/empty/nested")).unwrap();
    run_scan(&f.root, "Fixture", &f.index, &ScanProgress::default()).unwrap();
    let names: Vec<String> = reader(&f)
        .empty_dirs(100)
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert!(names.contains(&"nested".to_owned()));
    assert!(names.contains(&"old".to_owned()));
}

#[test]
fn lists_unreadable_folders() {
    use std::os::unix::fs::PermissionsExt;
    let f = scanned_fixture();
    let locked = f.root.join("locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    run_scan(&f.root, "Fixture", &f.index, &ScanProgress::default()).unwrap();
    let found = reader(&f).unreadable_dirs(100).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(found, [locked.to_string_lossy().into_owned()]);
}
