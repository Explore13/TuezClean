//! Two-step delete: `prepare` builds a reviewable plan; `execute` runs it once, after the
//! user confirmed both modals. Every item is re-checked by the guard right before removal,
//! and skipped if it changed since the user reviewed it.

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use serde::Serialize;

use super::log::{ActionEntry, ActionLog, Method};
use super::trash::{Trasher, remove_permanently};
use crate::error::{AppError, AppResult};
use crate::safety::{Blocked, Guard};

/// Above these, the confirm modal requires typing DELETE (also enforced here).
pub const LARGE_BYTES: i64 = 10_000_000_000;
pub const LARGE_COUNT: usize = 1_000;
pub const CONFIRM_WORD: &str = "DELETE";
/// A reviewed plan must be confirmed within this time.
const PLAN_TTL: Duration = Duration::from_secs(15 * 60);
/// Most paths accepted in one plan.
pub const MAX_PLAN_ITEMS: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fingerprint {
    dev: u64,
    ino: u64,
    mtime: i64,
    is_dir: bool,
}

fn fingerprint(path: &Path) -> Option<Fingerprint> {
    let m = fs::symlink_metadata(path).ok()?;
    Some(Fingerprint {
        dev: m.dev(),
        ino: m.ino(),
        mtime: m.mtime(),
        is_dir: m.is_dir(),
    })
}

/// Bytes freed by removing `path` (allocated size; symlinks not followed; hard links counted per entry).
pub fn measure(path: &Path) -> i64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    let mut total = meta.blocks().saturating_mul(512);
    if meta.is_dir() {
        let mut stack = vec![path.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(m) = entry.metadata() else { continue };
                total = total.saturating_add(m.blocks().saturating_mul(512));
                if m.is_dir() {
                    stack.push(entry.path());
                }
            }
        }
    }
    i64::try_from(total).unwrap_or(i64::MAX)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlanItem {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: i64,
    /// Set when the guard refuses this item; it will not be deleted.
    pub blocked: Option<Blocked>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeletePlan {
    pub id: u64,
    pub items: Vec<PlanItem>,
    pub permanent: bool,
    /// Size and count of items that will actually be removed.
    pub total_size: i64,
    pub allowed_count: usize,
    pub requires_typed_confirmation: bool,
    /// Test builds simulate deletes unless explicitly allowed.
    pub dry_run: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Trashed,
    Deleted,
    Simulated,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ItemResult {
    pub path: String,
    pub outcome: Outcome,
    pub size: i64,
    pub message: Option<String>,
    /// Action-log id for undo.
    pub action_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeleteResult {
    pub results: Vec<ItemResult>,
    pub freed: i64,
    pub dry_run: bool,
}

struct StoredPlan {
    plan: DeletePlan,
    fingerprints: HashMap<String, Fingerprint>,
    created: Instant,
}

pub struct DeleteService {
    pub guard: RwLock<Guard>,
    trasher: Box<dyn Trasher>,
    pub log: ActionLog,
    plans: Mutex<HashMap<u64, StoredPlan>>,
    next_id: Mutex<u64>,
}

impl DeleteService {
    pub fn new(guard: Guard, trasher: Box<dyn Trasher>, log: ActionLog) -> Self {
        Self {
            guard: RwLock::new(guard),
            trasher,
            log,
            plans: Mutex::new(HashMap::new()),
            next_id: Mutex::new(1),
        }
    }

    /// Check and measure the requested paths. Nothing is changed.
    pub fn prepare(
        &self,
        paths: &[String],
        permanent: bool,
        dry_run: bool,
    ) -> AppResult<DeletePlan> {
        if paths.is_empty() {
            return Err(AppError::Delete("nothing selected".into()));
        }
        if paths.len() > MAX_PLAN_ITEMS {
            return Err(AppError::Delete(format!(
                "too many items at once (max {MAX_PLAN_ITEMS})"
            )));
        }
        // Drop duplicates and items inside another selected folder (they go with it).
        let mut unique: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        unique.sort();
        unique.dedup();
        let selected = unique.clone();
        unique.retain(|p| {
            !selected
                .iter()
                .any(|other| other != p && p.starts_with(other))
        });

        let guard = self.guard.read().unwrap_or_else(PoisonError::into_inner);
        // One look at running apps and open files for the whole plan, then items in parallel.
        let snapshot = guard.snapshot();
        let checked: Vec<(PlanItem, Option<Fingerprint>)> = unique
            .par_iter()
            .map(|path| {
                let display = path.to_string_lossy().into_owned();
                let blocked = match &snapshot {
                    Ok(snap) => guard.check_with(path, snap.as_ref()).err(),
                    Err(_) => guard.check(path).err(),
                };
                let fp = fingerprint(path);
                let item = PlanItem {
                    name: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| display.clone()),
                    is_dir: fp.is_some_and(|f| f.is_dir),
                    size: if blocked.is_none() { measure(path) } else { 0 },
                    path: display,
                    blocked,
                };
                (item, fp)
            })
            .collect();
        drop(snapshot);
        drop(guard);
        let mut items = Vec::with_capacity(checked.len());
        let mut fingerprints = HashMap::new();
        for (item, fp) in checked {
            if let Some(fp) = fp {
                fingerprints.insert(item.path.clone(), fp);
            }
            items.push(item);
        }

        let allowed: Vec<&PlanItem> = items.iter().filter(|i| i.blocked.is_none()).collect();
        let total_size = allowed.iter().map(|i| i.size).sum();
        let allowed_count = allowed.len();
        let id = {
            let mut next = self.next_id.lock().unwrap_or_else(PoisonError::into_inner);
            let id = *next;
            *next += 1;
            id
        };
        let plan = DeletePlan {
            id,
            permanent,
            total_size,
            allowed_count,
            requires_typed_confirmation: permanent
                || total_size > LARGE_BYTES
                || allowed_count > LARGE_COUNT,
            dry_run,
            items,
        };
        let mut plans = self.plans.lock().unwrap_or_else(PoisonError::into_inner);
        plans.retain(|_, p| p.created.elapsed() < PLAN_TTL);
        plans.insert(
            id,
            StoredPlan {
                plan: plan.clone(),
                fingerprints,
                created: Instant::now(),
            },
        );
        Ok(plan)
    }

    /// Run a confirmed plan. Single use: the plan is consumed even if items fail.
    pub fn execute(
        &self,
        plan_id: u64,
        confirmation: Option<&str>,
        now: i64,
    ) -> AppResult<DeleteResult> {
        let expired =
            || AppError::Delete("this review expired; please select the items again".into());
        let stored = {
            let mut plans = self.plans.lock().unwrap_or_else(PoisonError::into_inner);
            let entry = plans.get(&plan_id).ok_or_else(expired)?;
            if entry.created.elapsed() >= PLAN_TTL {
                plans.remove(&plan_id);
                return Err(expired());
            }
            // A wrong confirmation keeps the plan so the user can retype.
            if entry.plan.requires_typed_confirmation && confirmation != Some(CONFIRM_WORD) {
                return Err(AppError::Delete(format!(
                    "type {CONFIRM_WORD} to confirm this delete"
                )));
            }
            plans.remove(&plan_id).ok_or_else(expired)?
        };
        let plan = stored.plan;

        let guard = self.guard.read().unwrap_or_else(PoisonError::into_inner);
        let snapshot = guard.snapshot();
        let mut results = Vec::new();
        let mut freed = 0;
        for item in plan.items.iter().filter(|i| i.blocked.is_none()) {
            let path = Path::new(&item.path);
            let skip = |message: String| ItemResult {
                path: item.path.clone(),
                outcome: Outcome::Skipped,
                size: 0,
                message: Some(message),
                action_id: None,
            };
            if fingerprint(path) != stored.fingerprints.get(&item.path).copied() {
                results.push(skip(
                    "It changed after you reviewed it, so it was not touched.".into(),
                ));
                continue;
            }
            let verdict = match &snapshot {
                Ok(snap) => guard.check_with(path, snap.as_ref()),
                Err(_) => guard.check(path),
            };
            if let Err(blocked) = verdict {
                results.push(skip(blocked.reason));
                continue;
            }
            if plan.dry_run {
                log::info!("dry run: would remove {}", item.path);
                results.push(ItemResult {
                    path: item.path.clone(),
                    outcome: Outcome::Simulated,
                    size: item.size,
                    message: None,
                    action_id: None,
                });
                continue;
            }
            let removed = if plan.permanent {
                remove_permanently(path).map(|()| (Method::Permanent, None))
            } else {
                self.trasher
                    .trash(path)
                    .map(|t| (Method::Trash, Some(t.to_string_lossy().into_owned())))
            };
            match removed {
                Ok((method, trash_path)) => {
                    freed += item.size;
                    let entry = self.log.record(ActionEntry {
                        id: 0,
                        time: now,
                        method,
                        original_path: item.path.clone(),
                        trash_path,
                        size: item.size,
                        undone: false,
                        detail: None,
                    });
                    let (action_id, message) = match entry {
                        Ok(e) => (Some(e.id), None),
                        Err(err) => (
                            None,
                            Some(format!(
                                "Removed, but the history could not be saved: {err}"
                            )),
                        ),
                    };
                    results.push(ItemResult {
                        path: item.path.clone(),
                        outcome: if method == Method::Trash {
                            Outcome::Trashed
                        } else {
                            Outcome::Deleted
                        },
                        size: item.size,
                        message,
                        action_id,
                    });
                }
                Err(err) => results.push(ItemResult {
                    path: item.path.clone(),
                    outcome: Outcome::Failed,
                    size: 0,
                    message: Some(err.to_string()),
                    action_id: None,
                }),
            }
        }
        Ok(DeleteResult {
            results,
            freed,
            dry_run: plan.dry_run,
        })
    }
}

#[cfg(test)]
mod tests;
