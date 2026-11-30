//! Classifier tests on a scanned fixture "home" in a temp dir.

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

fn write(path: &Path, bytes: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![1u8; bytes]).unwrap();
}

/// Set modification time to 1 Jan 2020 (fixture files only).
fn age(path: &Path) {
    let ok = Command::new("touch")
        .args(["-t", "202001010000"])
        .arg(path)
        .status()
        .unwrap();
    assert!(ok.success());
}

struct Env {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    index: IndexReader,
    guard: Guard,
    rules: Vec<Rule>,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("me");
    write(&home.join("Code/active/package.json"), 10);
    write(&home.join("Code/active/node_modules/dep/index.js"), 40_000);
    write(&home.join("Code/stale/package.json"), 10);
    write(&home.join("Code/stale/node_modules/dep/index.js"), 50_000);
    age(&home.join("Code/stale/package.json"));
    age(&home.join("Code/stale"));
    write(&home.join("Code/web/.next/cache.bin"), 30_000);
    write(&home.join("Code/android/build.gradle"), 10);
    write(&home.join("Code/android/.gradle/cache.bin"), 20_000);
    write(&home.join(".gradle/caches/x.bin"), 20_000);
    write(&home.join("Library/Caches/com.example.app/data"), 25_000);
    write(&home.join("Downloads/Setup.dmg"), 60_000);
    write(&home.join("Downloads/old.pdf"), 15_000);
    age(&home.join("Downloads/old.pdf"));
    write(&home.join("Downloads/new.pdf"), 15_000);
    write(&home.join("Downloads/.env"), 100);
    age(&home.join("Downloads/.env"));

    let data = tmp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let index_path = data.join("index.sqlite");
    run_scan(&home, "Home", &index_path, &ScanProgress::default()).unwrap();
    let index = IndexReader::open(&index_path, DisplayPaths::identity())
        .unwrap()
        .unwrap();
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
        rules: load_rules().unwrap(),
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn category<'a>(cats: &'a [Category], id: &str) -> Option<&'a Category> {
    cats.iter().find(|c| c.rule_id == id)
}

fn names(c: Option<&Category>) -> Vec<String> {
    c.map(|c| c.items.iter().map(|i| i.path.clone()).collect())
        .unwrap_or_default()
}

#[test]
fn bundled_rules_are_valid_and_unique() {
    let rules = load_rules().unwrap();
    assert!(rules.len() >= 8);
    let ids: HashSet<&str> = rules.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids.len(), rules.len(), "duplicate rule ids");
    assert!(
        rules
            .iter()
            .all(|r| !r.title.is_empty() && !r.reason.is_empty() && !r.restore.is_empty())
    );
}

#[test]
fn suggests_caches_as_safe() {
    let e = env();
    let cats = suggestions(
        &e.rules,
        &e.index,
        &e.guard,
        &e.home,
        now(),
        &HashSet::new(),
    )
    .unwrap();
    let build = category(&cats, "build-cache").unwrap();
    assert_eq!(build.level, Level::Safe);
    assert_eq!(
        names(Some(build)),
        [e.home.join("Code/web/.next").to_string_lossy()]
    );
    let caches = category(&cats, "app-caches").unwrap();
    assert_eq!(
        names(Some(caches)),
        [e.home
            .join("Library/Caches/com.example.app")
            .to_string_lossy()]
    );
    assert!(caches.total >= 25_000);
}

#[test]
fn node_modules_only_for_inactive_projects() {
    let e = env();
    let cats = suggestions(
        &e.rules,
        &e.index,
        &e.guard,
        &e.home,
        now(),
        &HashSet::new(),
    )
    .unwrap();
    let nm = category(&cats, "node-modules-inactive").unwrap();
    assert_eq!(nm.level, Level::Review);
    assert_eq!(
        names(Some(nm)),
        [e.home.join("Code/stale/node_modules").to_string_lossy()]
    );
    assert!(nm.items[0].last_activity.is_some());
}

#[test]
fn project_gradle_but_not_home_gradle() {
    let e = env();
    let cats = suggestions(
        &e.rules,
        &e.index,
        &e.guard,
        &e.home,
        now(),
        &HashSet::new(),
    )
    .unwrap();
    assert_eq!(
        names(category(&cats, "project-gradle")),
        [e.home.join("Code/android/.gradle").to_string_lossy()]
    );
}

#[test]
fn downloads_rules_and_no_double_listing() {
    let e = env();
    let cats = suggestions(
        &e.rules,
        &e.index,
        &e.guard,
        &e.home,
        now(),
        &HashSet::new(),
    )
    .unwrap();
    assert_eq!(
        names(category(&cats, "installers")),
        [e.home.join("Downloads/Setup.dmg").to_string_lossy()]
    );
    // old.pdf is old; new.pdf is not; the old .env is protected and never suggested.
    assert_eq!(
        names(category(&cats, "old-downloads")),
        [e.home.join("Downloads/old.pdf").to_string_lossy()]
    );
    let all: Vec<String> = cats.iter().flat_map(|c| names(Some(c))).collect();
    let unique: HashSet<&String> = all.iter().collect();
    assert_eq!(all.len(), unique.len(), "an item appears in two categories");
    assert!(all.iter().all(|p| !p.ends_with(".env")));
}

#[test]
fn large_old_file_rule_uses_size_and_age() {
    let e = env();
    let rule = Rule {
        id: "big".into(),
        level: Level::Review,
        title: "Big".into(),
        matcher: Match {
            files_at_least_bytes: Some(14_000),
            older_than_days: Some(180),
            ..Match::default()
        },
        reason: "r".into(),
        restore: "r".into(),
    };
    let cats = suggestions(&[rule], &e.index, &e.guard, &e.home, now(), &HashSet::new()).unwrap();
    // Only old.pdf is both big enough and old; Setup.dmg and node_modules files are new.
    assert_eq!(
        names(category(&cats, "big")),
        [e.home.join("Downloads/old.pdf").to_string_lossy()]
    );
}

#[test]
fn classify_path_for_live_listings() {
    let e = env();
    let c = |rel: &str| classify_path(&e.rules, &e.guard, &e.home, &e.home.join(rel));
    assert_eq!(c("Code/web/.next"), Some(Level::Safe));
    assert_eq!(c("Library/Caches/com.example.app"), Some(Level::Safe));
    assert_eq!(c("Code/stale/node_modules"), Some(Level::Review));
    assert_eq!(c("Code/active/node_modules"), None, "active project");
    assert_eq!(c("Downloads/Setup.dmg"), Some(Level::Review));
    assert_eq!(c("Downloads/.env"), Some(Level::Keep));
    assert_eq!(c("Documents"), Some(Level::Keep));
    assert_eq!(c("Code/active/package.json"), None);
}

#[test]
fn project_activity_ignores_caches_and_counts_git() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("p");
    write(&project.join("src.ts"), 1);
    age(&project.join("src.ts"));
    write(&project.join("node_modules/x"), 1); // new, but ignored
    age(&project);
    let old = project_last_activity(&project).unwrap();
    assert!(now() - old > 365 * DAY);
    write(&project.join(".git/HEAD"), 1); // recent git activity counts
    assert!(now() - project_last_activity(&project).unwrap() < DAY);
}

#[test]
fn ignored_items_are_not_suggested() {
    let e = env();
    let ignored: HashSet<String> = [e
        .home
        .join("Downloads/Setup.dmg")
        .to_string_lossy()
        .into_owned()]
    .into();
    let cats = suggestions(&e.rules, &e.index, &e.guard, &e.home, now(), &ignored).unwrap();
    assert!(category(&cats, "installers").is_none());
}
