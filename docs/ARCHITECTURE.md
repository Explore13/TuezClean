# DiskPilot architecture

How DiskPilot is built, how each feature works end to end, and the optimizations that keep it small and fast.

Related documents: [SAFETY.md](../SAFETY.md) (safety contract, highest priority), [PLAN.md](../PLAN.md) (product plan and phases), [README.md](../README.md).

---

## 1. Big picture

DiskPilot is a Tauri 2 app: a **Rust core** does all disk work, and a **React 19 + TypeScript UI** runs in the system WebView (WKWebView). There is no bundled browser engine and no Node runtime in the shipped app, so the app is about 7 MB.

```mermaid
flowchart LR
  subgraph UI["UI (React 19, TypeScript, Tailwind 4)"]
    Views["views/*"] --> Comps["components/*"]
    Views --> IPC["lib/ipc.ts<br/>(only Tauri client)"]
  end
  IPC -- "invoke() / events" --> Cmd["commands/*<br/>(thin IPC layer)"]
  subgraph Core["Rust core (src-tauri/src)"]
    Cmd --> State["AppState"]
    State --> Scanner["scanner + scan_job"]
    State --> Index["index (SQLite)"]
    State --> Guard["safety::Guard"]
    State --> Delete["actions (delete, trash, moves, log)"]
    State --> Classifier["classifier (rules.json)"]
    State --> Files["files (browse, recents, spotlight, watch)"]
    State --> Dup["duplicates (+ Drive)"]
    State --> Monitor["monitor (alerts, trend)"]
    State --> Cleaners["cleaners (dev tools, Ollama)"]
    State --> Organizer["organizer"]
    State --> Explainer["explainer (local Ollama)"]
    Delete --> Guard
    Organizer --> Guard
  end
  Scanner --> Disk[("Disk<br/>/System/Volumes/Data")]
  Files --> Disk
  Index --> DB[("index.sqlite")]
  Explainer --> Ollama["Ollama<br/>127.0.0.1:11434"]
```

### Layers

| Layer | Folder | Rule |
|-------|--------|------|
| Views | `src/views` | One screen each. State and layout only; no direct Tauri calls. |
| Components | `src/components` | Shared building blocks (table, modal, confirm flows, treemap, chart). |
| UI library | `src/lib` | `ipc.ts` is the **only** place that calls Tauri. Pure helpers (formatting, treemap layout, row building) are unit-tested. |
| Commands | `src-tauri/src/commands` | Validate input, call a service, return typed results. No business logic. |
| Services | `src-tauri/src/*` | All logic. Free of Tauri where possible so they can be tested directly. |
| Platform | `src-tauri/src/platform` | Everything that touches macOS Foundation (firmlinks, volume capacity). |

Design principles: single responsibility per module, dependencies passed in (the guard's runtime probe and the Trash back-end are traits, so tests use fakes), and rules as data (`resources/rules.json`) instead of code.

---

## 2. Repository layout

```
DiskPilot/
├── src/                      React UI
│   ├── app/                  App shell, sidebar, hooks (useScan, useSettings, useFullDiskAccess)
│   ├── views/                Recents, Files, Overview, Cleanup (+ DevTools, Keep), Duplicates,
│   │                         Search, Organize, History, Settings, FullDiskAccess
│   ├── components/           FileTable, VirtualRows, Modal, ConfirmDeleteFlow, ConfirmCommandFlow,
│   │                         ExplainDialog, ExplanationPanel, Treemap, TrendChart, PathBar, …
│   ├── lib/                  ipc.ts, format.ts, treemap.ts, fileRows.ts, duplicateSelection.ts
│   └── styles/index.css      Design tokens (light and dark)
├── src-tauri/
│   ├── src/
│   │   ├── lib.rs            Plugins, commands, tray, monitor start-up
│   │   ├── state.rs          AppState shared by all commands
│   │   ├── scan_job.rs       One full scan: walker threads + writer thread + atomic swap
│   │   ├── scanner/          Parallel metadata-only walker
│   │   ├── index/            SQLite schema, bulk writer, read queries
│   │   ├── safety/           Guard, protected locations, runtime probe (ps / lsof)
│   │   ├── actions/          Delete service, Trash, organizer moves, action log (undo)
│   │   ├── classifier/       rules.json → cleanup suggestions and safety levels
│   │   ├── files/            Live folder listing, Recents, Spotlight, FSEvents watcher, open/reveal
│   │   ├── duplicates/       Duplicate files, Google Drive matching, byte comparison
│   │   ├── monitor/          Free-space checks, alerts, digest, trend
│   │   ├── cleaners/         Developer-tool clean commands, Ollama models
│   │   ├── organizer/        Tidy-up proposals, empty and nested folders
│   │   ├── explainer/        Local AI explanations over HTTP to 127.0.0.1
│   │   ├── platform/         Firmlinks, volume capacity
│   │   ├── commands/         Tauri command handlers
│   │   ├── settings.rs       User preferences
│   │   ├── permissions.rs    Full Disk Access check
│   │   └── tray.rs           Menu bar icon and menu
│   ├── resources/rules.json  Cleanup rules (data, not code)
│   ├── examples/bench_scan   Read-only scan benchmark
│   └── tests/                Integration tests (temporary folders only)
├── scripts/                  gates.sh, build-app.sh, generate-icons.py
└── assets/                   App and tray icons
```

---

## 3. App lifecycle

1. `main.rs` calls `lib::run()`.
2. Plugins are registered: `log`, `notification`, `autostart` (open at login with a `--background` flag).
3. The app becomes an **Accessory** app: menu bar icon, no Dock icon.
4. `AppState` is created with the app data folder (`~/Library/Application Support/dev.diskpilot.desktop`). It opens the last index if one exists, so screens show data instantly without rescanning.
5. The tray icon is created. Left click opens the window; right click shows **Open** / **Quit DiskPilot**.
6. The background monitor thread starts (first check after 20 s, then every 30 minutes).
7. Closing the window hides it; the app keeps running in the menu bar.
8. Without Full Disk Access, the UI shows the onboarding screen. The check opens `/Library/Application Support/com.apple.TCC/TCC.db`, which only processes with Full Disk Access can read (macOS has no public API for this).

### Files in the data folder

| File | Contents | How it is written |
|------|----------|-------------------|
| `index.sqlite` | The file index from the last completed scan | Built in a temp file, then renamed over the old one |
| `settings.json` | Preferences (alerts, ignored and protected paths, AI model, pinned folders) | Temp file + rename |
| `actions.json` | Action log for History and undo (kept 30 days) | Temp file + rename |
| `monitor.json` | Alert state (last alert, snooze, digest time) | Temp file + rename |
| `trend.json` | One free-space sample per day, kept 366 days | Temp file + rename |

All writes are atomic, so a crash never leaves a half-written file.

---

## 4. Scanning and the index

### Scanner (`scanner/`)

The scanner walks the **Data volume** (`/System/Volumes/Data`), which holds everything the user owns. Guarantees:

- **Metadata only.** It uses `lstat` and `readdir` and never opens file contents, so online-only cloud files are never downloaded.
- **Never follows symlinks**, so it cannot loop or escape the root.
- **Stays on one volume.** Mount points are recorded but not entered.
- **Hard links count once** (deduplicated by device + inode).
- **Real size on disk**: `st_blocks × 512` (allocated bytes, matching Finder), plus logical size.
- **Online-only files** are detected with the `SF_DATALESS` flag and marked in the index.
- **Unreadable folders** are recorded and the scan continues. The UI lists them with an explanation.

### Scan job (`scan_job.rs`)

```mermaid
sequenceDiagram
  participant UI
  participant State as AppState
  participant Walk as Walker (rayon pool)
  participant Write as Writer thread
  participant DB as temp index
  UI->>State: start_scan
  State->>Walk: walk /System/Volumes/Data
  loop every folder
    Walk->>Write: batch of rows (bounded channel, 256 batches)
    Write->>DB: insert (50,000 rows per transaction)
  end
  State-->>UI: scan://progress every 200 ms
  Write->>DB: build indexes, write meta
  DB->>DB: atomic rename to index.sqlite
  State-->>UI: scan://finished
```

- The walk runs on a dedicated **rayon** thread pool with 16 MB stacks (deep `node_modules` trees recurse deeply). Each folder's subfolders are walked in parallel (`into_par_iter`).
- Rows flow through a **bounded channel** to a single writer thread, so memory stays flat even when the disk is faster than SQLite.
- Progress counters are lock-free atomics, shared by the walker, the progress ticker and the cancel button.
- If the writer fails, it cancels the walk. If the scan is cancelled or fails, the temp database is discarded and the old index stays live.

### Index (`index/`)

One table, `entries`, one row per file or folder:

| Column | Meaning |
|--------|---------|
| `id`, `parent_id` | Tree structure |
| `name` | Raw bytes (BLOB). macOS names are not always valid UTF-8 |
| `is_dir` | Folder or file |
| `size`, `logical_size` | Allocated and apparent bytes; folders hold their recursive totals |
| `file_count` | Files inside (recursive) |
| `modified`, `created`, `accessed` | Unix seconds |
| `flags` | Bit 0 online-only, bit 1 unreadable, bit 2 other volume, bit 3 summarized |

Indexes (`parent_id, size DESC` and largest files) are created **once after the bulk insert**, which is much faster than maintaining them on every row.

**Summarized cache folders.** `node_modules`, `.turbo`, `.next`, `.nuxt`, `.svelte-kit`, `.parcel-cache`, `.gradle`, `DerivedData`, `Pods`, `__pycache__`, `.venv`, `venv` and `.pnpm-store` are measured in full, but their contents are not stored. This keeps the index about 4× smaller. Browsing inside them reads the disk live.

`IndexReader` answers every screen: children by size, largest files, search, empty folders, unreadable folders, duplicate size groups, folders by name, lookups by path, and folder sizes for the file manager.

### Paths users know (`platform/firmlinks.rs`)

The scanner sees `/System/Volumes/Data/Users/...`, but users know `/Users/...`. `DisplayPaths` reads `/usr/share/firmlinks` and converts in both directions, so the UI always shows Finder paths and the core can map them back.

### Volume capacity (`platform/volume.rs`)

Free space uses `NSURLVolumeAvailableCapacityForImportantUsageKey`, the same number Finder shows. It includes purgeable space; a plain `statfs` would under-report it.

---

## 5. Screens and how they work

### Overview

Reads the index: the volume usage bar, a **treemap** of the biggest folders (squarified layout in `lib/treemap.ts`, single-blue ramp from `--dp-map-1` to `--dp-map-8`), biggest folders and files, free-space history, and unreadable folders. Every item has Reveal, Copy path and Explain.

### Files (file manager)

`files/browse.rs` lists a folder **live** from disk (`lstat` and `readdir` only): hidden flag (`UF_HIDDEN` and dot files), online-only flag, kind, and dates. Folder sizes come from the index (`child_stats`), so a folder shows its real size without walking it again. The table is virtualized and fully keyboard driven. Open, Reveal in Finder, Open in Terminal and Quick Look run `/usr/bin/open` and `qlmanage` with direct arguments (no shell).

### Recents

`files/recents.rs` asks **Spotlight** (`mdfind`) for items opened, added, created or modified in a time range, then reads extra attributes with `mdls` in chunks of 100. Noise is filtered: `.git`, `.Trash`, `.cache`, `target`, `build`, `dist`, hidden folders, and `~/Library` below its top level. Sorting by opened, modified, created, added, name, size or kind happens in the UI.

**Live updates:** `files/watch.rs` watches the home folder with **FSEvents** (`notify` crate). Bursts are debounced into one `recents://changed` event every 3 s. There is no polling.

### Clean up

`classifier/` loads `resources/rules.json` (compiled into the binary). Each rule has a level, a title, a match, a reason and how to restore:

| Rule | Level |
|------|-------|
| Build caches | 🟢 safe |
| Xcode build data | 🟢 safe |
| App caches | 🟢 safe |
| Gradle project caches | 🟢 safe |
| `node_modules` of inactive projects | 🟡 review |
| Python environments of inactive projects | 🟡 review |
| CocoaPods of inactive projects | 🟡 review |
| Installers in Downloads | 🟡 review |
| Old downloads | 🟡 review |
| Large files not used in 6 months | 🟡 review |

Matches can be folder names, exact paths, children of a path, extensions, age, file size, or "inside a Gradle project". **Inactive project** means the project's own files and git activity (`HEAD`, `index`, `logs/HEAD`, `FETCH_HEAD`) have not changed for the rule's number of days; cache folders and `.git` internals are ignored when measuring activity.

For each rule, candidates come from the index, items that no longer exist are skipped, conditions are applied, and **protected items are never suggested**. An item matches only the first rule. Ignored paths (Settings) are excluded. Categories are sorted largest first.

The same rules give every row in Files, Search and other lists its 🟢 / 🟡 / 🔴 safety dot (`classify_path`).

### Developer tools (`cleaners/`)

Each cleaner runs the tool's **own** clean command with a fixed argument list (npm cache, pnpm store, yarn cache, Homebrew cleanup, Docker prune, unavailable simulators, and more). The command is shown before it runs. Commands never go through a shell, time out after 15 minutes, and keep only the last 4,000 characters of output. Apps started from Finder lack the terminal's `PATH`, so `tools.rs` searches Homebrew, nvm, Volta, Bun, Cargo and similar locations.

Path-based items (Gradle caches, Android emulators, Xcode data) use the normal guarded delete instead.

**Ollama models** are listed with `ollama list` and removed with `ollama rm <name>`. A name is accepted only if it is in the current list.

### Duplicates (`duplicates/`)

1. The index gives groups of files with the **same size** (up to 2,000 groups).
2. Hard links and online-only files are excluded.
3. Candidates are compared **byte for byte** (`compare.rs`): first and last 64 KB, then the full file in 256 KB chunks only if the edges match. Most non-duplicates are rejected after reading 128 KB.
4. A **read budget** (30 GB) caps the total bytes read; the UI says when it ran out.
5. Protected copies are shown but cannot be selected, and the UI always keeps at least one copy.

**Google Drive (Mode A, no sign-in, `drive.rs`).** The Drive for desktop folder lists every Drive file, mostly as online-only placeholders. DiskPilot reads only their metadata (name, size, flags) and matches files on this Mac by name and size (10 MB and larger). Contents are compared only when the Drive copy is already downloaded; placeholders are never opened. Files inside the Drive folder are never offered for deletion, because that would delete them from Drive. The `DriveSource` trait is ready for a later sign-in mode with exact MD5 matching.

Results are **cached per scan**, and **Check again** forces a fresh check.

### Search

Queries the index by name, with kind, minimum size and age filters. Hidden files are included. Results use the same virtualized table as Files.

### Organize (`organizer/` and `actions/moves.rs`)

The organizer only **proposes**; nothing changes until the user confirms.

- **Tidy moves**: a file directly inside Downloads or Desktop may move only into a type folder (Installers, Images, Documents, Videos, Audio, Archives, Code, Other) of that same folder. Moves never overwrite, are checked by the guard, and are logged for undo.
- **Empty folders** (up to 5,000) can be moved to the Trash.
- **Code projects** and **deeply nested folders** (4+ levels) are listed only, never moved (SAFETY.md).

### History

Shows the action log. Items moved to the Trash can be **put back** for 30 days; organizer moves can be moved back.

### Settings

Alert thresholds (low 20%, critical 10% by default), big-file alert size, weekly digest, open at login, Ask AI on/off and model, Check Ollama, ignored suggestions, extra protected paths, the colour guide (what 🟢 🟡 🔴 mean), and the Google Drive note.

---

## 6. Deleting safely

Deleting is the only dangerous thing DiskPilot does, so it is designed in two steps with checks at both ends.

```mermaid
sequenceDiagram
  participant UI as ConfirmDeleteFlow
  participant Svc as DeleteService
  participant G as Guard
  participant T as Trash (NSFileManager)
  participant L as ActionLog
  UI->>Svc: prepare(paths)
  Svc->>G: one runtime snapshot (ps + lsof)
  par for each path
    Svc->>G: static rules + contents + snapshot
  end
  Svc-->>UI: plan (allowed, blocked with reasons, total size)
  UI->>UI: modal 1: review list (Explain on each row)
  UI->>UI: modal 2: confirm (type DELETE when large)
  UI->>Svc: execute(plan id, confirm word)
  loop each item
    Svc->>G: check again
    Svc->>Svc: fingerprint unchanged?
    Svc->>T: move to Trash (or simulate in debug builds)
    Svc->>L: record (for undo)
  end
  Svc-->>UI: result (removed, skipped, freed)
```

### The guard (`safety/`)

`Guard` is the single choke point for every delete and move. A path is blocked if:

- **It is not a clean full path** (relative, `..` or `.`).
- **It is protected by location** (`safety/rules.rs`): system folders, `/`, `/Applications`, `/Users`, home root folders (Desktop, Documents, Downloads, Library, Workspace…), secrets (`~/.ssh`, `~/.gnupg`, `~/.oci`, `~/.aws`, `~/.kube`, `~/.npmrc`, Keychains…), personal data (Mail, Messages, Calendars, Contacts, Notes, Photos, Music, TV libraries), cloud folders (`~/Library/CloudStorage`, iCloud Drive), DiskPilot's own files, or paths the user protected in Settings. **Ancestors are protected too**: deleting `~/.config` would delete `~/.config/gcloud`.
- **It is a secrets file** (`.env`, `.env.*`).
- **It is part of a git project** and not inside a rebuildable folder (`node_modules`, `target`, `build`, `dist`, `out`, `.cache`, `coverage`, or another summarized folder).
- **It contains anything protected.** The folder is walked (no symlinks) looking for protected paths, `.git` and `.env` files, up to 3,000,000 entries; beyond that it is kept as "cannot verify".
- **An app is running from it**, or **a file inside is open** in an app.
- **Any check cannot be completed.** When in doubt, the item is kept.

Everything inside a cache folder is rebuildable, so a package's own `.git` or `.env.example` inside `node_modules` does not block deleting `node_modules`.

**Runtime snapshot.** Checking open files per folder with `lsof +D` was slow and unreliable. Instead, `SystemProbe` runs `ps` and a system-wide `lsof -n -P -w -F n` **once per delete**, and answers every path from memory. Paths are compared in all their forms (firmlink and symlink variants). `lsof` has a 20 s timeout and its output is read concurrently so the pipe never blocks.

### The delete service (`actions/delete.rs`)

- **prepare** checks all items in parallel against one snapshot, measures sizes, and stores a **fingerprint** (device, inode, modified time, folder or file) for each allowed item. A plan holds up to 20,000 items, expires after 15 minutes, and can be used once.
- **execute** requires the plan id and, above 1,000 items or 10 GB, the word `DELETE` (enforced in Rust, not only in the UI). It takes a fresh runtime snapshot, checks each item with the guard again, and skips anything whose fingerprint changed.
- **Trash** goes through `NSFileManager.trashItemAtURL` (`objc2-foundation`), which returns the item's new location so it can be put back.
- **Debug builds simulate deletes** unless the user turns on real deletes in Settings. The UI shows a dry-run banner.

### Undo (`actions/log.rs`)

Every removal and move is logged with its original and new path. **Put back** moves an item from the Trash to where it was, as long as nothing now exists there. Entries are kept for 30 days.

### In the UI

`ConfirmDeleteFlow` shows two keyed modals. Focus starts on **Cancel**, Escape closes, and focus is trapped inside. Blocked items show the reason, and every row has **Explain**.

---

## 7. Background monitor (`monitor/`)

One thread checks free space every 30 minutes (and on request). The decisions live in `monitor/rules.rs` as pure functions with no I/O, so every threshold and timing rule is unit-tested.

- **Low space** below 20% free and **critical** below 10% (configurable), with snooze. Reminders at most once a day. While snoozed, alert state is left untouched.
- **Weekly digest** notification.
- **Big new file** alerts, driven by FSEvents (no polling).
- **Menu bar status** shows the current free space.
- **Trend**: one free-space sample per day (the latest check of that day), kept for a year, drawn by `TrendChart` with a table view for screen readers.

---

## 8. Explain and the local AI (`explainer/`, `commands/smart.rs`)

`explain_item` combines three sources:

1. **Protection**: if the guard blocks the item, the plain-language reason.
2. **DiskPilot's rule**: the matching rule's title, reason and how to restore it (`matching_rule`).
3. **Local AI** (only when Ask AI is on): DiskPilot asks Ollama at `127.0.0.1:11434` for a structured answer with `LEVEL`, `WHAT`, `RISK`, `BREAKS`, `SAFE` and `RESTORE` sections, shown as "What it is", "If you delete it", "Could stop working", "Not affected" and "To get it back".

Privacy: only the path and the names and sizes of up to 20 of the largest items inside are sent, never file contents, and only to 127.0.0.1. The HTTP client is a minimal HTTP/1.1 client from the Rust standard library (no extra dependency), with a 90 s timeout. The AI's level is a suggestion only; the guard alone decides what can be removed.

In the UI, `useExplain()` and `ExplainButton` (`components/ExplainDialog.tsx`) give one shared dialog that every list uses: Files, Recents, Search, Overview, Clean up, Developer folders, Duplicates, Organize, and the delete review.

---

## 9. UI architecture

- **React 19 + TypeScript (strict)**, **Tailwind 4** with design tokens in `styles/index.css` (light and dark).
- **One IPC client** (`lib/ipc.ts`) with typed requests and responses. Errors arrive as `{ kind, message }` (`AppError` in Rust), so the UI can branch on `kind` and show `message` as is.
- **State** is local to each view plus small hooks (`useScan`, `useSettings`, `useFullDiskAccess`). There is no global store.
- **Events**: `scan://progress`, `scan://finished`, `recents://changed`.
- **Virtualized lists** (`VirtualRows`, `@tanstack/react-virtual`) render only the visible rows, so 100,000-item folders scroll smoothly.
- **Accessibility**: keyboard navigation in tables, focus-trapped modals, `aria` labels, tooltips, and table views for charts.
- **Consistent visuals**: one blue accent (checkboxes, chart, map ramp), safety dots in three colours, centred settings and tool pages.

---

## 10. Optimizations

| Area | Technique | Effect |
|------|-----------|--------|
| Scan | Parallel walk on a rayon pool; metadata only (`lstat`), no file contents | Whole-disk scans in seconds, no cloud downloads |
| Scan | Walker and SQLite writer on separate threads with a bounded channel | Disk and database work overlap; flat memory |
| Scan | 50,000 rows per transaction; indexes built once after the insert | Fast bulk writes |
| Scan | Lock-free atomic progress counters, UI updated every 200 ms | No lock contention, smooth progress |
| Index | Cache folder contents not stored (summarized folders) | About 4× smaller index |
| Index | Names stored as raw bytes | No conversion cost, exact paths |
| Index | Atomic swap of the finished database | Readers never see a half-written scan; old data stays usable |
| Startup | Last index opened at launch | Screens show data instantly |
| Files | Folder sizes from the index, listing live from disk | Real folder sizes without walking folders again |
| Recents | Spotlight instead of walking the disk; `mdls` in chunks of 100 | Fast queries across the home folder |
| Live updates | FSEvents with a 3 s debounce; no polling | About 0% CPU when idle |
| Delete checks | One `ps` + `lsof` snapshot per delete, items checked in parallel | Replaced per-folder `lsof` calls (0.46 s each) with one 0.18 s snapshot |
| Duplicates | Same-size groups from the index; compare edges (64 KB) before full contents; 30 GB read budget | Most non-duplicates rejected after reading 128 KB |
| Duplicates | Results cached per scan; own database connection | Other screens stay responsive while a check runs |
| Monitor | One light check every 30 minutes | Negligible background cost |
| AI | Standard-library HTTP client | No extra dependency |
| UI | Virtualized rows; lazy work per view | Smooth scrolling in huge folders |
| Binary | Release profile: LTO, `codegen-units = 1`, `opt-level = 3`, `panic = "abort"`, stripped | About 7 MB app |
| Code | `unsafe_code = "deny"`; Foundation calls through `objc2` safe bindings | Memory safety |

---

## 11. Error handling

- Every error that reaches the UI is an `AppError` variant (Scan, Index, Delete, Undo, Cleaner, Explainer, Rules, LoginItem, and others). It serializes to `{ "kind": "...", "message": "..." }`, and messages are plain language.
- Services return `AppResult<T>`. Commands never panic on bad input; they return a validation error.
- When a safety check cannot be completed, the result is "kept", never "allowed".

---

## 12. Testing and quality gates

`pnpm gates` runs, in order: ESLint, Prettier check, TypeScript, clippy with `-D warnings`, `cargo fmt --check`, Vitest, `cargo test`, then the app build.

- **Rust unit tests** cover the scanner, index, guard, delete service, action log, classifier, monitor rules, duplicates, organizer, cleaners and explainer parsing.
- **Rust integration tests** (`src-tauri/tests`) run full scans and deletes against temporary folders.
- **UI tests** (Vitest and Testing Library) cover each view and the shared components, with the IPC layer mocked.
- Tests use **temporary folders only**, never real user files (SAFETY.md).
- `examples/bench_scan` measures scan speed on any folder (read-only).

---

## 13. Build and signing

- `scripts/build-app.sh` builds the release app and signs it with the local `DiskPilot Local Signing` certificate if it exists, otherwise ad-hoc.
- A stable signature keeps Full Disk Access across rebuilds.
- Icons are generated by `scripts/generate-icons.py` and `pnpm tauri icon`.

---

## 14. Extending DiskPilot

| To add | Where |
|--------|-------|
| A cleanup rule | `src-tauri/resources/rules.json` (no code change) |
| A protected location | `src-tauri/src/safety/rules.rs`, with a test |
| A summarized cache folder | `SUMMARIZED_FOLDERS` in `src-tauri/src/scanner/mod.rs` |
| A developer-tool cleaner | `src-tauri/src/cleaners/mod.rs` (fixed arguments, no shell) |
| A Drive source (sign-in mode) | Implement the `DriveSource` trait in `src-tauri/src/duplicates/drive.rs` |
| A command | Service function, then a thin handler in `commands/`, then a typed wrapper in `src/lib/ipc.ts` |
