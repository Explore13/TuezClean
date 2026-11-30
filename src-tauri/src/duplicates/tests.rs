//! Duplicate and Drive-match tests on a scanned temp "home".

use super::drive::{Confidence, DriveFile, DriveSource, LocalFolderSource, match_drive};
use super::*;
use crate::platform::firmlinks::DisplayPaths;
use crate::safety::{Guard, RuntimeProbe};
use crate::scan_job::run_scan;
use crate::scanner::ScanProgress;
use std::path::PathBuf;

struct NoProbe;
impl RuntimeProbe for NoProbe {
    fn running_under(&self, _: &Path) -> std::io::Result<bool> {
        Ok(false)
    }
    fn open_files_under(&self, _: &Path, _: bool) -> std::io::Result<bool> {
        Ok(false)
    }
}

fn bytes(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

fn write(path: &Path, data: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, data).unwrap();
}

struct Env {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    index: IndexReader,
    guard: Guard,
}

fn scan(home: &Path, data: &Path) -> IndexReader {
    let index_path = data.join("index.sqlite");
    run_scan(home, "Home", &index_path, &ScanProgress::default()).unwrap();
    IndexReader::open(&index_path, DisplayPaths::identity())
        .unwrap()
        .unwrap()
}

fn env(setup: impl FnOnce(&Path)) -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("me");
    std::fs::create_dir_all(&home).unwrap();
    setup(&home);
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let index = scan(&home, &data);
    let guard = Guard::new(
        &home,
        DisplayPaths::identity(),
        vec![data],
        vec![],
        Box::new(NoProbe),
    );
    Env {
        _tmp: tmp,
        home,
        index,
        guard,
    }
}

#[test]
fn finds_byte_identical_copies_only() {
    let e = env(|h| {
        let photo = bytes(2_000_000, 1);
        write(&h.join("Downloads/IMG_1.jpg"), &photo);
        write(&h.join("Documents/IMG_1 copy.jpg"), &photo);
        write(&h.join("Desktop/other.jpg"), &bytes(2_000_000, 2)); // same size, different bytes
        write(&h.join("Downloads/small.txt"), &bytes(10, 1)); // below minimum
    });
    let report = find(
        &e.index,
        &|p| e.guard.check_static(p).is_err(),
        &e.home,
        u64::MAX,
    )
    .unwrap();
    assert!(!report.partial);
    assert_eq!(report.groups.len(), 1);
    let g = &report.groups[0];
    assert_eq!(g.files.len(), 2);
    assert_eq!(g.reclaimable, 2_000_000);
    assert!(g.files.iter().all(|f| !f.protected));
}

#[test]
fn hard_links_are_not_duplicates() {
    let e = env(|h| {
        write(&h.join("Downloads/a.bin"), &bytes(1_500_000, 3));
        std::fs::create_dir_all(h.join("Documents")).unwrap();
        std::fs::hard_link(h.join("Downloads/a.bin"), h.join("Documents/a-link.bin")).unwrap();
    });
    assert!(
        find(
            &e.index,
            &|p| e.guard.check_static(p).is_err(),
            &e.home,
            u64::MAX
        )
        .unwrap()
        .groups
        .is_empty()
    );
}

#[test]
fn protected_copies_are_shown_but_not_counted_as_removable() {
    let e = env(|h| {
        let data = bytes(3_000_000, 4);
        write(&h.join("Code/app/.git/HEAD"), b"ref");
        write(&h.join("Code/app/assets/logo.psd"), &data);
        write(&h.join("Downloads/logo.psd"), &data);
    });
    let report = find(
        &e.index,
        &|p| e.guard.check_static(p).is_err(),
        &e.home,
        u64::MAX,
    )
    .unwrap();
    let g = &report.groups[0];
    assert_eq!(g.files.iter().filter(|f| f.protected).count(), 1);
    // The project copy stays; the Downloads copy can go.
    assert_eq!(g.reclaimable, 3_000_000);
}

#[test]
fn stops_at_the_read_budget() {
    let e = env(|h| {
        let data = bytes(2_000_000, 5);
        write(&h.join("a/x.bin"), &data);
        write(&h.join("b/x.bin"), &data);
    });
    let report = find(&e.index, &|p| e.guard.check_static(p).is_err(), &e.home, 1).unwrap();
    assert!(report.partial);
}

/// Fake Drive listing (lets tests model online-only placeholders).
struct FakeDrive {
    root: PathBuf,
    files: Vec<DriveFile>,
}
impl DriveSource for FakeDrive {
    fn roots(&self) -> Vec<PathBuf> {
        vec![self.root.clone()]
    }
    fn files(&self) -> Vec<DriveFile> {
        self.files.clone()
    }
}

#[test]
fn drive_exact_match_when_both_copies_are_on_disk() {
    let report_pdf = bytes(2_000_000, 7);
    let e = env(|h| {
        write(&h.join("Documents/report.pdf"), &report_pdf);
        write(
            &h.join("Library/CloudStorage/GoogleDrive-me/My Drive/report.pdf"),
            &report_pdf,
        );
        // Same name and size, different content: not a match.
        write(&h.join("Documents/notes.pdf"), &bytes(300_000, 1));
        write(
            &h.join("Library/CloudStorage/GoogleDrive-me/My Drive/notes.pdf"),
            &bytes(300_000, 2),
        );
    });
    let source =
        LocalFolderSource::with_roots(vec![e.home.join("Library/CloudStorage/GoogleDrive-me")]);
    let report = match_drive(
        &e.index,
        &source,
        &|p| e.guard.check_static(p).is_err(),
        u64::MAX,
    )
    .unwrap();
    assert_eq!(report.drive_files, 2);
    assert_eq!(report.matches.len(), 1);
    let m = &report.matches[0];
    assert_eq!(m.confidence, Confidence::Exact);
    assert!(m.local_path.ends_with("Documents/report.pdf"));
    // Files inside the Drive folder are never suggested for deletion.
    assert!(
        report
            .matches
            .iter()
            .all(|m| !m.local_path.contains("CloudStorage"))
    );
}

#[test]
fn drive_likely_and_possible_matches_without_reading_placeholders() {
    let e = env(|h| {
        write(&h.join("Downloads/scan.pdf"), &bytes(200_000, 1));
        write(&h.join("Movies/holiday.mov"), &bytes(12_000_000, 1));
        write(&h.join("Movies/clip.mov"), &bytes(400_000, 1)); // too small for a name-less match
    });
    let root = e.home.join("Library/CloudStorage/GoogleDrive-me");
    let drive = FakeDrive {
        root: root.clone(),
        files: vec![
            // Placeholders: these paths do not exist; reading them would fail the test.
            DriveFile {
                path: root.join("My Drive/Scan.PDF"),
                name: "Scan.PDF".into(),
                size: 200_000,
                dataless: true,
            },
            DriveFile {
                path: root.join("My Drive/video.mov"),
                name: "video.mov".into(),
                size: 12_000_000,
                dataless: true,
            },
            DriveFile {
                path: root.join("My Drive/c2.mov"),
                name: "c2.mov".into(),
                size: 400_000,
                dataless: true,
            },
        ],
    };
    let report = match_drive(
        &e.index,
        &drive,
        &|p| e.guard.check_static(p).is_err(),
        u64::MAX,
    )
    .unwrap();
    let find_m = |suffix: &str| {
        report
            .matches
            .iter()
            .find(|m| m.local_path.ends_with(suffix))
            .map(|m| m.confidence)
    };
    assert_eq!(
        find_m("Downloads/scan.pdf"),
        Some(Confidence::Likely),
        "name match is case-insensitive"
    );
    assert_eq!(find_m("Movies/holiday.mov"), Some(Confidence::Possible));
    assert_eq!(find_m("Movies/clip.mov"), None);
    assert_eq!(
        report.matches[0].confidence,
        Confidence::Likely,
        "stronger matches first"
    );
}

#[test]
fn lists_large_downloaded_drive_files() {
    let e = env(|h| {
        write(
            &h.join("Library/CloudStorage/GoogleDrive-me/My Drive/big.zip"),
            &bytes(drive::MIN_DOWNLOADED_SIZE as usize, 9),
        );
    });
    let source =
        LocalFolderSource::with_roots(vec![e.home.join("Library/CloudStorage/GoogleDrive-me")]);
    let report = match_drive(
        &e.index,
        &source,
        &|p| e.guard.check_static(p).is_err(),
        u64::MAX,
    )
    .unwrap();
    assert_eq!(report.downloaded.len(), 1);
    assert!(report.downloaded[0].path.ends_with("big.zip"));
}

#[test]
fn no_drive_folder_means_empty_report() {
    let e = env(|h| write(&h.join("Documents/a.pdf"), &bytes(200_000, 1)));
    let source = LocalFolderSource::discover(&e.home);
    let report = match_drive(
        &e.index,
        &source,
        &|p| e.guard.check_static(p).is_err(),
        u64::MAX,
    )
    .unwrap();
    assert!(report.accounts.is_empty());
    assert!(report.matches.is_empty());
}

#[test]
fn cloud_copies_are_labelled_and_protected() {
    let e = env(|h| {
        let data = bytes(2_000_000, 8);
        write(&h.join("Downloads/plan.pdf"), &data);
        write(
            &h.join("Library/CloudStorage/GoogleDrive-me/My Drive/plan.pdf"),
            &data,
        );
    });
    let report = find(
        &e.index,
        &|p| e.guard.check_static(p).is_err(),
        &e.home,
        u64::MAX,
    )
    .unwrap();
    let g = &report.groups[0];
    let drive = g
        .files
        .iter()
        .find(|f| f.path.contains("GoogleDrive"))
        .unwrap();
    assert_eq!(drive.location, Location::GoogleDrive);
    assert!(drive.protected, "never deletable from here");
    let local = g
        .files
        .iter()
        .find(|f| f.path.contains("Downloads"))
        .unwrap();
    assert_eq!(local.location, Location::Local);
    assert!(!local.protected);
    assert_eq!(g.reclaimable, 2_000_000);
}

#[test]
fn locations_are_recognised() {
    let home = Path::new("/Users/me");
    assert_eq!(
        location_of(Path::new("/Users/me/Documents/a"), home),
        Location::Local
    );
    assert_eq!(
        location_of(
            Path::new("/Users/me/Library/CloudStorage/GoogleDrive-a@b.com/My Drive/x"),
            home
        ),
        Location::GoogleDrive
    );
    assert_eq!(
        location_of(
            Path::new("/Users/me/Library/Mobile Documents/com~apple~CloudDocs/x"),
            home
        ),
        Location::Icloud
    );
    assert_eq!(
        location_of(Path::new("/Users/me/Library/CloudStorage/Dropbox/x"), home),
        Location::OtherCloud
    );
}
