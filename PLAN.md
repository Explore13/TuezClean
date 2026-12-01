# TuezClean — Plan

A lightweight macOS menu bar app that shows where your storage goes, tells you what is safe to delete, finds local copies of files already in Google Drive, alerts you when the disk fills up, and deletes with one click — but **never deletes anything on its own**.

---

## 1. Goals

| # | Goal | What it means in practice |
|---|------|---------------------------|
| 1 | **Lightweight & fast** | Tauri app (Rust core), < 20 MB on disk, < 120 MB RAM when idle, full scan of 1 TB in under a minute, later scans in seconds |
| 2 | **Smart** | Knows what developer caches, build folders, simulators, and app caches are, and how to rebuild them. Optional local AI (Ollama) explains unknown folders |
| 3 | **Easy to understand** | Plain-language labels ("Turborepo build cache — rebuilt automatically on next build"), colour-coded safety, one visual map of the disk |
| 4 | **Three safety levels** | 🟢 **Safe to delete** · 🟡 **Review first** · 🔴 **Keep** |
| 5 | **Google Drive duplicates** | Finds files on your Mac that already exist in Google Drive and suggests deleting the local copy |
| 6 | **Low-storage alert** | Notification when free space drops below 20% (configurable) |
| 7 | **Cleanup reminders** | Periodic nudge: "Caches grew 12 GB since last week" |
| 8 | **Easy deletion** | Delete one item, a selection, or a whole category in one click; always show the full path; Reveal in Finder / Copy path / Open in Terminal |
| 9 | **Find & reorganize** | Search everything (including hidden folders Finder hides) and get suggestions to tidy Downloads, Desktop, scattered projects |

**Hard rule:** the app only *suggests*. Every deletion or move needs an explicit click, and goes to the Trash by default.

---

## 2. Why this is needed (findings from this Mac, 30 Nov 2026)

Real data from a scan of this machine — these become the first test cases:

| Item | Size | Category |
|------|------|----------|
| `.turbo` caches in 2 Next.js monorepos | **151 GB** | 🟢 Safe — build cache |
| `node_modules` (354 folders) | 36 GB | 🟢/🟡 — safe in inactive projects |
| Android emulator (Pixel_7a) | 30 GB | 🟡 — wipe data, or delete snapshots |
| iOS simulators + runtimes | ~40 GB (cleaned to ~8 GB) | 🟡 |
| `~/Library/Caches` | 30 GB | 🟢 |
| Ollama models | 29 GB | 🟡 — keep the ones you use |
| npm / pnpm / gradle / yarn caches | ~30 GB | 🟢 |
| Docker | 17 GB | 🟡 |
| `.next`, `build`, `Pods` | ~18 GB | 🟢 |

Finder shows none of these clearly: most are hidden dot-folders or inside `~/Library`. ~250–300 GB was recoverable without losing any work.

---

## 3. Tech stack

Decided 30 Nov 2026: **Tauri 2** (Rust core + React/TypeScript UI). Not Swift.

| Layer | Choice | Why |
|-------|--------|-----|
| App shell | **Tauri 2** | ~10 MB app, uses macOS WKWebView (no bundled Chromium), tray/menu bar support |
| Core (scan, classify, delete, monitor) | **Rust** (stable, edition 2024) | As fast as native for disk work; memory-safe |
| UI | **React 19 + TypeScript (strict) + Tailwind CSS**, built with **Vite** | Owner's stack; small, consistent tokens; own minimal components |
| Package manager | **pnpm** | Already installed |
| Minimum OS | **macOS 26+** | No legacy code paths |
| App shape | **Menu bar (tray) app** + main window on demand | Always available, small footprint |
| Scanner | Parallel directory walk in Rust (rayon work-stealing), `lstat` per entry, never follows symlinks, never opens file contents, stays on one volume. Scans the Data volume (`/System/Volumes/Data`) and shows Finder paths via `/usr/share/firmlinks` | Fastest metadata read; safe; no double counting |
| Sizes | Allocated size = `st_blocks × 512` (handles sparse files); hard links counted once (dev+inode) | Matches what deleting actually frees |
| Live updates | **FSEvents** via `notify` crate | Re-scan only changed folders |
| Index storage | **SQLite** via `rusqlite` (bundled) in `~/Library/Application Support/dev.tuezclean.desktop/index.sqlite`; each scan writes a temp file then atomically replaces it | Fast queries, instant app start |
| "Last used" / Recents | Spotlight via built-in `/usr/bin/mdfind` (+ `mdfind -live`) | No extra dependency, live updates |
| Move to Trash | `NSFileManager trashItemAtURL` (via `objc2-foundation`) — returns the Trash location, enabling exact undo | Native Trash behaviour + undo |
| Free space | `NSURLVolumeAvailableCapacityForImportantUsageKey` (via `objc2-foundation`) | Matches Finder / About This Mac |
| Background checks | Login item via `tauri-plugin-autostart`, low-frequency timer in Rust | Alerts without a heavy daemon |
| Notifications | `tauri-plugin-notification` | Native macOS notifications |
| Google Drive | Local Drive for desktop folder (`~/Library/CloudStorage/GoogleDrive-…`); Google API later (Phase 9) | See §6 |
| Optional AI | **Ollama** on `localhost:11434` | Explains unknown folders; data never leaves the Mac |
| Signing | **Self-signed local certificate** ("TuezClean Local Signing"), no Apple account | Stable signature keeps Full Disk Access granted across rebuilds |
| Distribution | Local build only, **not** App Store | Sandbox would block full-disk scanning and cleanup commands |
| Quality tools | ESLint + `tsc --noEmit` + Vitest (UI); `cargo clippy -D warnings` + `cargo fmt --check` + `cargo test` (Rust) | See CLAUDE.md Gates |

Permission needed: **Full Disk Access** (the app guides the user to System Settings on first run).

### Approved dependencies (anything else needs owner approval)
- Rust: `tauri`, `tauri-build`, `tauri-plugin-notification`, `tauri-plugin-autostart`, `serde`, `serde_json`, `thiserror`, `rusqlite` (bundled), `rayon`, `notify`, `objc2`, `objc2-foundation`, `log`, `tauri-plugin-log`; dev: `tempfile`.
- UI: `react`, `react-dom`, `@tauri-apps/api`, `@tauri-apps/plugin-notification`, `@tauri-apps/plugin-autostart`, `@tanstack/react-virtual`; dev: `vite`, `@vitejs/plugin-react`, `typescript`, `tailwindcss`, `@tailwindcss/vite`, `vitest`, `jsdom`, `@testing-library/react`, `@testing-library/user-event`, `eslint`, `typescript-eslint`, `eslint-plugin-react-hooks`, `@tauri-apps/cli`, `prettier`, plus type/config helpers `@types/react`, `@types/react-dom`, `@types/node`, `@eslint/js`, `globals`, `@testing-library/jest-dom`. TypeScript pinned to 6.0.x (typescript-eslint does not support 7 yet).

---

## 4. Architecture

```
┌──────────────────────────── TuezClean.app ────────────────────────────┐
│                                                                       │
│  Menu bar UI ─┐                                                       │
│  Main window ─┼──▶ ViewModels ──▶ Core services                       │
│  Notifications┘                                                       │
│                                                                       │
│  Core services                                                        │
│   ├─ Scanner         walk disk, collect size/dates, write to index    │
│   ├─ Watcher         FSEvents → incremental rescans                   │
│   ├─ Index (SQLite)  files, folders, sizes, last-used, category       │
│   ├─ Classifier      rules engine → 🟢 / 🟡 / 🔴 + reason             │
│   ├─ Cleaners        per-category actions (trash, or tool command)    │
│   ├─ DriveMatcher    local ↔ Google Drive duplicate detection         │
│   ├─ Organizer       tidy-up suggestions (dry run + move)             │
│   ├─ Monitor         free-space checks, alerts, reminders             │
│   ├─ Explainer       optional Ollama "what is this folder?"           │
│   └─ ActionLog       every delete/move recorded, with undo            │
└───────────────────────────────────────────────────────────────────────┘
```

---

## 5. Smart classification (the core)

Each scanned item gets: **category**, **safety level**, **reason**, **how to get it back**.

### 🟢 Safe to delete — rebuilt automatically, no data loss
- Build caches: `.turbo`, `.next`, `dist`, `build`, `.gradle` (project), `DerivedData`, `Pods`, `target` (Rust), `__pycache__`
- Package caches: `~/.npm`, pnpm store, Yarn cache, `~/.gradle/caches`, `~/.cache/pip`, Homebrew cache
- App caches: `~/Library/Caches/*`, browser caches
- Unavailable iOS simulators, Xcode archives older than N months
- Docker dangling images / build cache
- Trash, old logs

### 🟡 Review first — probably fine, but your call
- `node_modules` / `venv` in projects not opened for 30+ days
- Files in Downloads older than 90 days
- Very large files (> 1 GB) not opened in 6 months
- Local files that already exist in Google Drive (§6)
- Duplicate files (same size + same hash)
- Emulators / simulators, Ollama models, Docker images in use, old iOS device backups
- Large `.dmg`, `.zip`, `.pkg` installers

### 🔴 Keep — never offered for one-click delete
- Source code, `.git` folders, Documents, Desktop work files, Photos library, Mail, Keychains, `~/.ssh`, `~/.oci`, `.env` files
- Anything in `/System`, `/usr`, app bundles that are running
- Files open right now (checked before delete)

### How rules work
- Rules live in a bundled **JSON file** (path pattern + conditions + level + plain-language reason + restore hint), so new rules can be added without code changes.
- Conditions: path/name pattern, parent project type (has `package.json`, `turbo.json`, `Podfile`…), age, last opened, size.
- **Unknown big folders** → 🟡 with "Ask AI" button: sends only the folder path, top file names and sizes to local Ollama → returns a one-line explanation + suggested level. Nothing goes to the internet.

### Example card
```
🟢 Turborepo build cache                                     88 GB
~/Workspace/Office/Projects/Terra-Wellness/terra-admin-nxt/.turbo
Rebuilt automatically on the next `turbo build` (first build will be slower).
[Move to Trash]  [Reveal in Finder]  [Copy path]  [Ignore]
```

---

## 6. Google Drive duplicate finder

Goal: "This file is on your Mac **and** in Google Drive → you can delete the local copy."

This Mac uses Drive for desktop in **streaming mode**: `~/Library/CloudStorage/GoogleDrive-…/My Drive` lists every Drive file, but most are online-only placeholders (macOS `dataless` flag — checked: 61 of 99 files, folder uses only 32 MB). Listing names, sizes and dates is free; **reading** a placeholder's content makes Drive download it.

### Mode A — Local folder only (default, no sign-in)
1. **Index the Drive folder** with metadata only (name, size, modified date, path, `dataless` flag). Never read placeholder contents → nothing downloaded.
2. **Match** local files outside the Drive folder:
   - Same size + same name → **likely duplicate** (🟡).
   - Same size, different name → **possible duplicate**, shown lower.
   - If the Drive copy is already downloaded (not dataless) → hash both → **exact duplicate**.
3. Works offline, no Google account access. Rare false positives possible (same name + size, different content), so the UI says "likely".

### Mode B — Exact matching (LATER, not in first build; Settings → "Connect Google Drive")

Not built now. Mode A ships alone. But design for it from day one so it plugs in without rework:
- `DriveMatcher` uses a `DriveSource` protocol (`listFiles()`, `checksum(for:)` optional). Mode A = `LocalFolderSource`; Mode B later = `GoogleAPISource`.
- Settings shows a "Connect Google Drive (optional)" row, disabled with "Coming later" until built.
- Index schema already has a nullable `driveMD5` column.

When built:
1. OAuth once, scope `drive.metadata.readonly` — read-only metadata; no file contents downloaded.
2. Fetch `md5Checksum` for every Drive file; refresh with the Drive *changes* API.
3. For size candidates, hash only the **local** file and compare with Drive's MD5 → **exact duplicate**, without downloading anything from Drive.

### Both modes
- **Offline files**: Drive files marked "Available offline" use local space → suggest switching big ones back to "online only" (frees space, keeps file in Drive) instead of deleting.
- Results show as 🟡 "Already in Google Drive — `My Drive/Projects/report.pdf`".
- Google Docs/Sheets/Slides have no real file/MD5 → skipped.
- **Never delete files *inside* the Drive folder** from TuezClean — that deletes them from Drive too. Show a clear warning; only offer "make online-only".

---

## 7. Alerts & reminders

| Trigger | Default | Notification |
|---------|---------|--------------|
| Free space < **20%** | On (configurable 5–60%) | "Only 18% free (179 GB). 150 GB is safe to clean →" |
| Free space < 10% | On | Critical alert |
| Weekly digest | Sunday evening | "Caches grew 12 GB this week. 3 projects untouched for 30 days hold 9 GB of `node_modules`." |
| Single new file > 5 GB | On | "New 8 GB file in Downloads" |
| Ignore / snooze | — | Snooze 1 day / 1 week, or ignore an item forever |

Free space is read with `volumeAvailableCapacityForImportantUsage` (includes purgeable space, matches what macOS reports).

---

## 8. Deleting — individually, by selection, or all in one click

- **Per item:** Move to Trash / Reveal in Finder / Copy path / Open in Terminal / Quick Look.
- **Multi-select:** checkboxes, ⌘-click, shift-click; running total "Selected: 42 items · 63 GB".
- **One click per category:** "Clean all 🟢 build caches (151 GB)" → confirmation sheet listing every path → go.
- **Tool-aware cleaners:** some things must be cleaned with their own tool, not `rm`:
  - `npm cache clean --force`, `pnpm store prune`, `docker system prune`, `xcrun simctl delete unavailable`, `xcrun simctl runtime delete`, `ollama rm`
  - The exact command is shown before it runs.
- **Double confirmation (every delete, no exceptions):**
  1. **Modal 1 — Review:** lists every item (name, full path, size, safety level) + total size and count. Buttons: `Cancel` (default, focused) / `Continue`.
  2. **Modal 2 — Confirm:** short final check — "Move 42 items (63 GB) to Trash?" For permanent delete or large actions (> 10 GB or > 1,000 items) the user must type `DELETE` to enable the button. Buttons: `Cancel` (default) / `Move to Trash` (destructive style).
  - Return/Enter never confirms a destructive action; `Cancel` is always the default. Same flow for single item, selection, and category.
  - Protected (🔴) items never reach these modals — trying shows the protection alert instead (see `SAFETY.md`).
- **Safety net:**
  - Default = **Move to Trash** (recoverable). "Delete permanently" is an explicit extra option.
  - 🔴 items cannot be bulk-deleted.
  - Check the file is not open (`lsof`) and not inside a running app.
  - **Action log** with undo (put back from Trash) for 30 days.
  - Option: empty Trash only for TuezClean-trashed items.

---

## 9. Find everything & reorganize

### Find
- One search box over the **whole index** — including hidden folders, `~/Library`, dot-folders Finder hides.
- Filters: type, size, age, last opened, safety level, location.
- Every result shows the **full path** with clickable breadcrumbs.
- "Where is my file?" — fuzzy name search, also finds by extension (`*.psd`).

### Visual map
- **Treemap / sunburst** of the disk, click to zoom into folders, colour by safety level.
- Top-level summary bar: System · Apps · Dev caches · Projects · Media · Documents · Other.

### Reorganize (suggestions only, always previewed)
- **Downloads / Desktop:** group by type and age (`Installers/`, `Images/`, `PDFs/`, `Archive/2025/`).
- **Scattered projects:** detect code projects outside `~/Workspace` and **list them with Reveal only** — SAFETY.md forbids TuezClean from moving source code (decided 30 Nov 2026).
- **Empty folders**, deeply nested single-child folders, duplicate folders.
- **Dry-run view:** "Before → After" tree; apply all, apply selected, or skip. Every move is logged and undoable.

---

## 9b. File manager (minimal Finder replacement for viewing)

A fast, simple browser so every file and folder — including hidden ones — is easy to see and reach, with its path always visible.

### Browse
- Two-pane layout: **sidebar** (Recents, Home, Workspace, Downloads, Desktop, Documents, Google Drive, pinned folders) + **list**.
- **Path bar always visible** at the top: clickable breadcrumbs, click-to-edit to type/paste a path (`~/Workspace/...`), `⌘⇧C` copies the path.
- Columns: Name · Size (real folder size from the index, not "--") · Date modified · Date created · Last opened · Kind · Safety level dot (🟢🟡🔴).
- Toggle: show hidden files (dot-folders, `~/Library`).
- Each row: Reveal in Finder · Copy path · Open · Open in Terminal · Quick Look (Space) · Move to Trash (goes through the double-confirm modals).
- Keyboard first: arrows, Enter to open folder, `⌘↑` up, `⌘F` filter, type-to-select.

### Recents (main screen)
- Shows **all recently used files and folders** in your home folder (where personal files live) — opened, created, modified, or downloaded — not just what Finder's Recents shows. Noise is filtered out: `~/Library`, `.git`, `.Trash`, `.cache`, build output (`target`, `build`, `dist`), cache folders (`node_modules` etc.), and hidden folders unless "Show hidden" is on. Newest 2,000 shown.
- Source: Spotlight metadata (`kMDItemLastUsedDate`, `kMDItemDateAdded`) via `mdfind` / `mdfind -live`, plus the TuezClean index for created/modified dates. Live-updating, no polling.
- **Sort by:** last opened · date modified · date created · date added · name · size · kind (ascending/descending, remembered).
- **Filter:** time range (today · 7 days · 30 days · custom) · type (documents, images, videos, code, archives, installers, folders) · location.
- **Group by** (optional): day · type · folder.
- Every item shows its full path under the name (muted, truncated in the middle, full path on hover).

### Principles
- Minimal: one list, one path bar, one sidebar. No toolbar clutter, no previews panel unless asked (Quick Look on Space).
- Fast: lists render lazily from the index; opening a folder with 100k items stays smooth.
- Read-first: browsing never changes anything. Any change (trash/move) uses the same safety service and modals.

---

## 10. UI

**Menu bar popover** (always one click away)
```
TuezClean                    286 GB free of 994 GB  ███████░░░ 69% used
──────────────────────────────────────────────────────────
🟢 Safe to clean          247 GB   [Clean…]
🟡 Review                  96 GB   [Review…]
☁️ Already in Drive         4 GB   [Review…]
──────────────────────────────────────────────────────────
Biggest:  .turbo (terra-admin-nxt) 88 GB · .turbo (connect-next) 63 GB
Last scan 2 min ago                     [Open TuezClean]
```

**Main window — sidebar**
1. Overview (map + summary)
2. **Recents** and **Files** (file manager, §9b)
3. Safe to clean 🟢
4. Review 🟡
5. Keep 🔴 (read-only, for understanding)
6. Google Drive duplicates ☁️
7. Large & old files
8. Search
9. Organize
10. History (action log + undo)
11. Settings (thresholds, schedules, excluded folders, Drive account, AI on/off)

---

## 11. Build phases

| Phase | Scope | Done when |
|-------|-------|-----------|
| **0. Setup** | Tauri + React/TS project, gates (lint/typecheck/test/build), menu bar (tray) shell, self-signed signing, Full Disk Access onboarding | App runs from menu bar, permission flow works |
| **1. Scanner + map (MVP)** | Fast scanner, SQLite index, treemap, biggest files/folders, full paths, Reveal/Copy path | Full scan of this Mac < 60 s; matches `du` within 1% |
| **2. File manager + Recents** | Browse with path bar, hidden-files toggle, columns incl. real folder size, Recents with sort (opened/modified/created/added/name/size/kind) + filters (§9b) | Any file reachable with its full path in ≤ 3 clicks; Recents updates live; 100k-item folder scrolls smoothly |
| **3. Classifier + delete** | JSON rules, 🟢🟡🔴, item/selection/category delete to Trash, double-confirm modals, protection alerts, action log + undo | Finds the 151 GB `.turbo` caches as 🟢; every delete passes both modals; protected items blocked with alert |
| **4. Alerts & reminders** | Free-space monitor, < 20% alert, weekly digest, login item | Alert fires when threshold crossed; idle RAM < 120 MB |
| **5. Dev-tool cleaners** | npm/pnpm/yarn/gradle/Docker/Xcode/simulators/Android AVD/Ollama | Each cleaner shows command + space freed |
| **6. Google Drive + duplicates** | Mode A only: local folder, name+size, no download, no sign-in. `DriveSource` protocol ready for Mode B. Also local duplicate files (same size + byte-identical), moved here from phase 3 because it shares the byte comparison | Flags a known duplicate without downloading any placeholder |
| **7. Find & organize** | Global search, filters, organize suggestions with dry-run | Can find any file incl. hidden ones; moves are undoable |
| **8. Smart extras** | Ollama explainer, "stale project" detection, trends graph | Unknown folder gets a sensible one-line explanation |
| **9. Google sign-in (later, on request)** | Mode B: optional read-only OAuth + MD5 exact matching | Exact matches, zero false positives on test set |

MVP = phases 0–4 (setup, scanner, file manager + Recents, safe delete, alerts). That alone solves most of today's problem.

---

## 12. Performance targets

| Metric | Target |
|--------|--------|
| App size | < 20 MB |
| Idle RAM (menu bar) | < 120 MB (WebView process included) |
| First full scan (1 TB, ~5 M files) | < 60 s |
| Incremental rescan | < 3 s |
| Idle CPU | ~0% (FSEvents, no polling) |
| App start to useful UI | < 0.5 s (from index) |

Techniques: known cache folders (`node_modules`, `.turbo`, `.next`, `.gradle`, `DerivedData`, `Pods`, `__pycache__`, `.venv`, …) are measured in full but their contents are **not stored** in the index (decided 30 Nov 2026 — keeps the index ~4× smaller; browsing inside them reads the disk live); parallel scan; batch SQLite writes; virtualized UI lists.

---

## 13. Safety & privacy

- Never auto-deletes or auto-moves. Suggestions only.
- Trash by default, undo log, 🔴 protection list, open-file check.
- Everything stays on the Mac. Google access is read-only metadata. AI is local Ollama by default; a cloud provider (Gemini, OpenAI, Anthropic, Grok) is optional and opt-in, with the key in the Keychain (added 2 Dec 2026).
- Excluded folders list (e.g. client projects you never want touched).
- No telemetry.

---

## 14. Project structure

```
TuezClean/
├── PLAN.md  CLAUDE.md  SAFETY.md
├── package.json  pnpm-lock.yaml  vite.config.ts  tsconfig.json  eslint.config.js
├── src/                       React UI
│   ├── app/                   App shell, routing between views, providers
│   ├── views/                 Overview, Recents, Files, Clean, Review, Keep, Drive, Large, Search, Organize, History, Settings
│   ├── components/            Minimal shared UI (Button, Modal, ConfirmDeleteFlow, PathBar, ItemRow, VirtualList, Treemap, SafetyDot…)
│   ├── lib/                   typed IPC client (only place that calls Tauri), formatters, hooks
│   └── styles/                Tailwind entry + design tokens
├── src-tauri/                 Rust core
│   ├── src/
│   │   ├── main.rs  lib.rs    app setup, tray, commands registration
│   │   ├── commands/          thin IPC layer → services
│   │   ├── scanner/           parallel walker, size accounting
│   │   ├── index/             SQLite schema, migrations, queries
│   │   ├── classifier/        rules.json + engine
│   │   ├── safety/            protected-path guard (single choke point for every delete/move)
│   │   ├── actions/           trash, permanent delete, move, undo, action log
│   │   ├── cleaners/          tool-based cleaners (npm, docker, simctl…)
│   │   ├── drive/             DriveSource trait, LocalFolderSource
│   │   ├── recents/           mdfind integration
│   │   ├── organizer/         tidy-up suggestions
│   │   ├── monitor/           free space, alerts, reminders
│   │   └── explainer/         Ollama client
│   ├── resources/rules.json
│   └── tests/                 integration tests on temp fixture trees
└── scripts/                   signing setup helper, gate runner
```

---

## 15. Decisions

1. Low-storage alert at **< 20% free** (configurable); critical at < 10%.
2. Minimum OS: **macOS 26+**.
5. Stack: **Tauri 2 + Rust + React/TypeScript + Tailwind**, pnpm. Not Swift.
6. Signing: **self-signed local certificate**, no Apple account.
7. Git: local repo, **one commit per finished phase**, never pushed, **no AI co-author line**.
8. Database: SQLite via `rusqlite`.
3. Google Drive: **local folder only for now** (Mode A, no sign-in). Google sign-in (Mode B) is **skipped for now**, but the code is structured so it can be added later as an optional Settings toggle.
4. Name: **TuezClean** (renamed from DiskPilot on 2 Dec 2026 because that name was taken on GitHub; old data is copied once from `dev.diskpilot.desktop`).
