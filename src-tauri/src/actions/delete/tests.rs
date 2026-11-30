//! Delete service tests. A fake Trash inside a temp dir is used; the real Trash is never touched.

use super::*;
use crate::platform::firmlinks::DisplayPaths;
use crate::safety::RuntimeProbe;

struct NoProbe;
impl RuntimeProbe for NoProbe {
    fn running_under(&self, _: &Path) -> std::io::Result<bool> {
        Ok(false)
    }
    fn open_files_under(&self, _: &Path, _: bool) -> std::io::Result<bool> {
        Ok(false)
    }
}

/// Moves items into `<tmp>/FakeTrash`, like the real Trash but contained in the test dir.
struct FakeTrash(PathBuf);
impl Trasher for FakeTrash {
    fn trash(&self, path: &Path) -> AppResult<PathBuf> {
        fs::create_dir_all(&self.0)?;
        let dest = self.0.join(path.file_name().unwrap_or_default());
        fs::rename(path, &dest)?;
        Ok(dest)
    }
}

struct Env {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    service: DeleteService,
}

fn write(path: &Path, bytes: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![1u8; bytes]).unwrap();
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("me");
    write(&home.join("Downloads/Setup.dmg"), 50_000);
    write(&home.join("Downloads/old.zip"), 20_000);
    write(&home.join("Library/Caches/app/blob"), 30_000);
    write(&home.join(".ssh/id_ed25519"), 100);
    let data = tmp.path().join("appdata");
    fs::create_dir_all(&data).unwrap();
    let guard = Guard::new(
        &home,
        DisplayPaths::identity(),
        vec![data.clone()],
        vec![],
        Box::new(NoProbe),
    );
    let service = DeleteService::new(
        guard,
        Box::new(FakeTrash(tmp.path().join("FakeTrash"))),
        ActionLog::load(&data, 1_000),
    );
    Env {
        _tmp: tmp,
        home,
        service,
    }
}

fn p(e: &Env, rel: &str) -> String {
    e.home.join(rel).to_string_lossy().into_owned()
}

#[test]
fn prepare_measures_and_flags_blocked_items_without_changing_anything() {
    let e = env();
    let plan = e
        .service
        .prepare(
            &[
                p(&e, "Downloads/Setup.dmg"),
                p(&e, ".ssh"),
                p(&e, "Library/Caches/app"),
            ],
            false,
            false,
        )
        .unwrap();
    assert_eq!(plan.items.len(), 3);
    let ssh = plan
        .items
        .iter()
        .find(|i| i.path.ends_with(".ssh"))
        .unwrap();
    assert!(ssh.blocked.is_some());
    assert_eq!(plan.allowed_count, 2);
    assert!(plan.total_size >= 80_000);
    assert!(!plan.requires_typed_confirmation);
    assert!(e.home.join("Downloads/Setup.dmg").exists());
}

#[test]
fn nested_selections_are_merged_into_their_folder() {
    let e = env();
    let plan = e
        .service
        .prepare(
            &[
                p(&e, "Library/Caches/app/blob"),
                p(&e, "Library/Caches/app"),
                p(&e, "Library/Caches/app"),
            ],
            false,
            false,
        )
        .unwrap();
    assert_eq!(plan.items.len(), 1);
    assert!(plan.items[0].path.ends_with("Library/Caches/app"));
}

#[test]
fn execute_moves_allowed_items_to_trash_logs_them_and_never_touches_blocked_ones() {
    let e = env();
    let plan = e
        .service
        .prepare(&[p(&e, "Downloads/Setup.dmg"), p(&e, ".ssh")], false, false)
        .unwrap();
    let result = e.service.execute(plan.id, None, 2_000).unwrap();
    assert_eq!(result.results.len(), 1);
    assert_eq!(result.results[0].outcome, Outcome::Trashed);
    assert!(result.freed >= 50_000);
    assert!(!e.home.join("Downloads/Setup.dmg").exists());
    assert!(
        e.home.join(".ssh/id_ed25519").exists(),
        "blocked item untouched"
    );
    let log = e.service.log.list();
    assert_eq!(log.len(), 1);
    assert!(log[0].can_undo());
    // Undo puts it back.
    e.service.log.undo(log[0].id).unwrap();
    assert!(e.home.join("Downloads/Setup.dmg").exists());
}

#[test]
fn dry_run_changes_nothing() {
    let e = env();
    let plan = e
        .service
        .prepare(&[p(&e, "Downloads/Setup.dmg")], false, true)
        .unwrap();
    assert!(plan.dry_run);
    let result = e.service.execute(plan.id, None, 2_000).unwrap();
    assert_eq!(result.results[0].outcome, Outcome::Simulated);
    assert!(result.dry_run);
    assert!(e.home.join("Downloads/Setup.dmg").exists());
    assert!(e.service.log.list().is_empty());
}

#[test]
fn permanent_delete_requires_typed_confirmation() {
    let e = env();
    let plan = e
        .service
        .prepare(&[p(&e, "Downloads/old.zip")], true, false)
        .unwrap();
    assert!(plan.requires_typed_confirmation);
    assert!(e.service.execute(plan.id, None, 2_000).is_err());
    assert!(e.service.execute(plan.id, Some("delete"), 2_000).is_err());
    assert!(e.home.join("Downloads/old.zip").exists());
    // The plan survives a wrong confirmation.
    let result = e.service.execute(plan.id, Some("DELETE"), 2_000).unwrap();
    assert_eq!(result.results[0].outcome, Outcome::Deleted);
    assert!(!e.home.join("Downloads/old.zip").exists());
    assert!(!e.service.log.list()[0].can_undo());
}

#[test]
fn large_selections_require_typed_confirmation() {
    let e = env();
    let paths: Vec<String> = (0..=LARGE_COUNT)
        .map(|i| {
            let f = e.home.join(format!("Downloads/many/f{i}"));
            write(&f, 1);
            f.to_string_lossy().into_owned()
        })
        .collect();
    let plan = e.service.prepare(&paths, false, false).unwrap();
    assert!(plan.requires_typed_confirmation);
}

#[test]
fn plans_are_single_use_and_ids_must_exist() {
    let e = env();
    let plan = e
        .service
        .prepare(&[p(&e, "Downloads/Setup.dmg")], false, false)
        .unwrap();
    e.service.execute(plan.id, None, 2_000).unwrap();
    assert!(e.service.execute(plan.id, None, 2_000).is_err());
    assert!(e.service.execute(9_999, None, 2_000).is_err());
}

#[test]
fn items_changed_after_review_are_skipped() {
    let e = env();
    let target = e.home.join("Downloads/old.zip");
    let plan = e
        .service
        .prepare(&[p(&e, "Downloads/old.zip")], false, false)
        .unwrap();
    // Replaced by a different file with the same name (new inode).
    fs::remove_file(&target).unwrap();
    write(&target, 99);
    let result = e.service.execute(plan.id, None, 2_000).unwrap();
    assert_eq!(result.results[0].outcome, Outcome::Skipped);
    assert!(target.exists());
}

#[test]
fn items_that_became_protected_are_skipped() {
    let e = env();
    let folder = e.home.join("Downloads/project");
    write(&folder.join("a.txt"), 10);
    let plan = e
        .service
        .prepare(&[folder.to_string_lossy().into_owned()], false, false)
        .unwrap();
    assert!(plan.items[0].blocked.is_none());
    // Becomes a git project before the user confirms.
    write(&folder.join(".git/HEAD"), 10);
    let result = e.service.execute(plan.id, None, 2_000).unwrap();
    assert_eq!(result.results[0].outcome, Outcome::Skipped);
    assert!(folder.join("a.txt").exists());
}

#[test]
fn rejects_empty_and_oversized_requests() {
    let e = env();
    assert!(e.service.prepare(&[], false, false).is_err());
    let too_many = vec![p(&e, "Downloads/Setup.dmg"); MAX_PLAN_ITEMS + 1];
    assert!(e.service.prepare(&too_many, false, false).is_err());
}

#[test]
fn measure_counts_nested_content() {
    let e = env();
    assert!(measure(&e.home.join("Library/Caches")) >= 30_000);
    assert_eq!(measure(&e.home.join("missing")), 0);
}
