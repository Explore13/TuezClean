# TuezClean — system design

How TuezClean works inside, step by step and feature by feature: how it stores and indexes data, how it decides what to suggest, how it stops itself from deleting anything important, what happens when the disk changes, how it avoids deadlocks and races, what it costs in CPU, RAM and disk, and why it is fast.

Related: [SAFETY.md](../SAFETY.md) (the safety contract), [PLAN.md](../PLAN.md) (product plan), [README.md](../README.md), [RELEASING.md](../RELEASING.md).

---

## 1. The system in one paragraph

TuezClean takes a **snapshot** of the disk (a full scan that reads only file metadata, never contents), stores it in a **single-table SQLite index** with folder sizes already added up, and answers almost every screen from that index in milliseconds. Things that must be current — folder listings, Recents, free space, and above all **every delete** — read the live disk instead. All destructive work goes through one **guard** that re-checks the real disk right before acting. The optional AI only *explains*; it never decides what can be deleted.

### Real numbers (this Mac, 1 TB SSD, Nov 2026)

| What | Value |
|------|-------|
| Items indexed (files + folders) | 2,663,773 (341,246 folders) |
| Full scan of the whole Mac | 43 s |
| Index size on disk | 237 MB (about 89 bytes per item) |
| App size | 7.2 MB (one 7.1 MB binary with the UI inside) |
| UI code shipped | 368 KB JavaScript + 22 KB CSS |
| Delete safety snapshot (all running apps + open files) | about 0.18 s, once per delete |
| Folders the scan could not read (protected by macOS) | 236, listed in the app |

---

## 2. Big picture

```mermaid
flowchart TB
  User((User)) --> UI
  subgraph App["TuezClean.app (one process + the system WebView)"]
    UI["UI<br/>React in WKWebView"] -- "typed commands / events" --> Core
    subgraph Core["Rust core"]
      Scan["Scanner<br/>(parallel, metadata only)"]
      Index[("SQLite index<br/>snapshot of the disk")]
      Live["Live readers<br/>folder listing, Spotlight, FSEvents"]
      Brain["Decision layer<br/>rules.json, duplicates, organizer"]
      Guard{{"Safety guard<br/>single choke point"}}
      Act["Actions<br/>Trash, moves, undo log"]
      Mon["Monitor<br/>free space, alerts, trend"]
      AI["Explainer<br/>Ollama or cloud AI"]
    end
  end
  Scan --> Index
  Index --> Brain
  Brain --> UI
  Live --> UI
  Act --> Guard
  Guard --> Disk[("Disk")]
  Scan --> Disk
  Live --> Disk
  Act --> Disk
  AI -. "names + sizes only" .-> Ollama["Ollama on this Mac"]
  AI -. "HTTPS, opt-in" .-> Cloud["Gemini / OpenAI / Claude / Grok"]
  Mon --> Notif["macOS notifications<br/>menu bar"]
```

Two kinds of data, on purpose:

| Kind | Source | Used for | Why |
|------|--------|----------|-----|
| **Snapshot** | SQLite index from the last scan | Overview map, biggest items, folder sizes, search, suggestions, duplicates | Adding up 2.6 M files takes 43 s; reading the answer from the index takes milliseconds |
| **Live** | The disk right now | Folder listings, Recents, free space, alerts, **every delete and move** | Must be correct now; the snapshot may be minutes or days old |

The rule that makes this safe: **the snapshot can only make a suggestion; only live checks can allow an action.**

---

## 3. Runtime model: processes and threads

TuezClean is one process. The UI runs in macOS's own WebView (WKWebView), which macOS hosts in a few helper processes. There is no bundled browser and no Node.js at runtime.

| Thread / process | Lives | Does | Normally |
|------------------|-------|------|----------|
| Main thread | Always | Window, menu bar icon, events | Idle |
| Command threads (async pool) | Per request | Answer UI commands (queries, explain, delete) | Idle |
| Monitor thread | Always | Checks free space every 30 min, sends alerts, records trend | Asleep |
| FSEvents watchers (2) | Always | Recents changes, big new files in your home folder | Asleep; woken by macOS |
| Scan pool (rayon, one per CPU core) | During a scan | Walks folders in parallel | Not running |
| Index writer thread | During a scan | Writes rows to SQLite | Not running |
| Progress ticker | During a scan | Sends progress to the UI every 200 ms | Not running |
| Child processes | Seconds | `ps`, `lsof` (delete checks), `mdfind`/`mdls` (Recents), tool cleaners, `ollama`, `curl` (cloud AI) | Not running |

When nothing is happening, TuezClean has **no polling loops**: every background thread is asleep, waiting on a timer or on macOS file events.

---

## 4. Storage design

### 4.1 Where things live

Data folder: `~/Library/Application Support/dev.tuezclean.desktop/`

| File | Holds | Size | Written how |
|------|-------|------|-------------|
| `index.sqlite` | Disk snapshot | ~89 B per item (237 MB here) | Built in a temp file, then renamed over the old one |
| `settings.json` | Preferences | < 1 KB | Temp file + rename |
| `actions.json` | History / undo log (30 days) | KB | Temp file + rename |
| `monitor.json` | Alert state (last alert, snooze) | < 1 KB | Temp file + rename |
| `trend.json` | One free-space sample per day (366 days) | ~15 KB max | Temp file + rename |
| macOS Keychain | Cloud AI API keys (service `dev.tuezclean.desktop.ai`) | — | Keychain API |

**Every write is atomic** (write a temp file, then rename). A crash or power cut leaves either the old file or the new file, never half of one.

Upgrading from the old name (DiskPilot): on first launch, if the new folder is empty, the five files are **copied** from `dev.diskpilot.desktop`. The old folder is never changed or deleted.

### 4.2 The index: why SQLite, and why this shape

SQLite is a single file, needs no server, is extremely well tested, and reads indexed rows in microseconds. It is compiled into the app (`rusqlite` with the bundled SQLite), so it does not depend on the system version.

**One table, one row per file or folder** (an *adjacency list*: each row points to its parent):

| Column | Meaning | Why it is there |
|--------|---------|-----------------|
| `id`, `parent_id` | Tree structure | Rebuild any path; list a folder's children |
| `name` (BLOB) | Raw bytes of the name | macOS names are not always valid UTF-8; exact bytes rebuild exact paths |
| `is_dir` | Folder or file | |
| `size` | **Allocated** bytes (what the disk really uses). For folders: the **total of everything inside**, added up during the scan | Folder sizes are instant: no adding up at query time |
| `logical_size` | Apparent bytes | Shown next to real size when they differ (sparse files, compression) |
| `file_count` | Files inside, recursive | "12,400 files" without counting again |
| `modified`, `created`, `accessed` | Dates | Age rules ("old downloads", "not used in 6 months") |
| `flags` | Online-only, unreadable, other volume, summarized | Safety and display decisions |

**Two indexes**, created once after the bulk insert:

| Index | Answers |
|-------|---------|
| `(parent_id, size DESC)` | "Children of this folder, biggest first" — the Overview map, the file manager's folder sizes |
| `(size DESC) WHERE is_dir = 0` (partial) | "Biggest files on the Mac" |

Name search scans the table (there is no full-text index, to keep the file small). It still takes well under a second because rows are small.

### 4.3 How the index stays small

- **Paths are not stored**, only names and a parent id. Storing 2.6 M full paths would roughly triple the size.
- **Cache folders are summarized.** `node_modules`, `.turbo`, `.next`, `.nuxt`, `.svelte-kit`, `.parcel-cache`, `.gradle`, `DerivedData`, `Pods`, `__pycache__`, `.venv`, `venv`, `.pnpm-store` are measured completely, but only the folder itself gets a row, not the hundreds of thousands of files inside. This keeps the index about **4× smaller** on a developer Mac. Browsing inside them reads the disk live.
- **Hidden system areas the user never browses** get no rows but still count toward their parent's size.
- Sizes and dates are integers; names are raw bytes.

### 4.4 Writing the index fast

- The scan writes into `index.sqlite.tmp`, with `journal_mode = OFF`, `synchronous = OFF` and an in-memory temp store. Normally that would be unsafe; here it is fine because if anything fails, the temp file is thrown away and rebuilt next time.
- Rows are inserted **50,000 per transaction**.
- Indexes are built **once at the end** instead of being updated on every insert.
- When finished, the temp file is **renamed** over `index.sqlite` (atomic on the same disk). Open readers are dropped and reopen the new file on next use.
- Readers open the file **read-only**, so nothing in the app can change a finished index.

---

## 5. Step by step: how each feature works

### 5.1 First launch

1. macOS starts TuezClean as a menu bar app (no Dock icon).
2. Old DiskPilot data is copied once if present (see 4.1).
3. Settings load (defaults if missing). The last index opens if one exists, so screens have data **instantly** without scanning.
4. The menu bar icon and the monitor thread start. The first free-space check runs after 20 s.
5. **Full Disk Access** is checked by trying to open `/Library/Application Support/com.apple.TCC/TCC.db`, a file only apps with Full Disk Access can read (macOS has no API to ask directly). Without access, the UI shows the steps to grant it.

### 5.2 Full scan

```mermaid
sequenceDiagram
  participant UI
  participant S as Scan pool (all cores)
  participant W as Writer thread
  participant DB as index.sqlite.tmp
  UI->>S: Scan
  par each folder, in parallel
    S->>S: readdir + lstat each entry (no file contents)
    S->>W: batch of rows (queue holds 256 batches max)
  end
  loop
    W->>DB: insert 50,000 rows per transaction
  end
  S-->>UI: progress every 200 ms (files, bytes, current folder)
  W->>DB: build 2 indexes, write scan info
  DB->>DB: rename over index.sqlite (atomic)
  S-->>UI: finished
```

1. The scan walks `/System/Volumes/Data`, the volume holding everything that is yours (apps, users, caches). The read-only system volume is skipped; it cannot be cleaned anyway.
2. Each folder is read with `readdir`, each entry with `lstat` (metadata only). **No file is ever opened.**
3. Subfolders are handed to the thread pool, so all CPU cores and the SSD's parallel queues are used.
4. Per entry:
   - **Size on disk** = `st_blocks × 512` (matches Finder; a 1 GB sparse file that uses 4 KB counts as 4 KB).
   - **Hard links** (same file under two names) are counted once, using (device, inode).
   - **Symlinks are never followed**, so the scan cannot loop or wander outside the disk.
   - **Other volumes** (USB drives, disk images) are noted but not entered.
   - **Online-only cloud files** (iCloud, Google Drive placeholders) are detected by the `SF_DATALESS` flag and never touched.
   - **Unreadable folders** (macOS privacy-protected) are recorded, counted, and listed in the app with an explanation. The scan continues.
5. Folder totals are added up on the way back up the tree, so each folder's row already holds its full size.
6. Rows flow to the writer through a **bounded queue**. If SQLite is slower than the disk, the walkers wait instead of filling RAM.
7. **Cancel** sets one atomic flag; every walker checks it and stops. The temp file is deleted and the old index stays in use.
8. Only one scan can run at a time; a second request gets "A scan is already running."

### 5.3 Overview, biggest items, search

All read from the index:
- **Disk map**: the biggest children of each folder (`parent_id, size DESC` index), laid out as a squarified treemap in the UI.
- **Biggest files**: the partial size index, top N.
- **Search**: name match with kind, size and age filters, including hidden files.
- **Free space**: always live from macOS (`NSURLVolumeAvailableCapacityForImportantUsageKey`, the same number Finder shows, including purgeable space).

### 5.4 Files (file manager) and Recents

- **Listing a folder** reads the disk live (`readdir` + `lstat`), so new files show immediately. Each subfolder's **size comes from the index** (one indexed query for all children), which is why folders show real sizes instantly instead of "--".
- **Recents** asks **Spotlight** (`mdfind`) for items opened, added, created or modified in a date range, then reads extra dates with `mdls` in chunks of 100. Noise (caches, `.git`, build output, deep `~/Library`) is filtered out.
- **Live updates**: an FSEvents watcher on the home folder signals changes; bursts are merged into one refresh every **3 s**. No polling.

### 5.5 How suggestions are made (Clean up)

Suggestions come from `rules.json`, a data file compiled into the app. Each rule says *what to match*, a *level*, *why*, and *how to get it back*.

```mermaid
flowchart LR
  R["rules.json<br/>(10 rules)"] --> C["Find candidates<br/>in the index"]
  C --> E{"Still on disk?"}
  E -- no --> X1["skip"]
  E -- yes --> P{"Rule conditions<br/>age, size, type,<br/>project inactive?"}
  P -- no --> X2["skip"]
  P -- yes --> G{"Guard: protected?"}
  G -- yes --> X3["never suggested"]
  G -- no --> I{"Ignored by user?"}
  I -- yes --> X4["skip"]
  I -- no --> S["Suggestion<br/>🟢 safe or 🟡 review"]
```

| Rule | Level | Matches |
|------|-------|---------|
| Build caches | 🟢 | Build and tool cache folders |
| Xcode build data | 🟢 | `DerivedData` |
| App caches | 🟢 | Folders inside `~/Library/Caches` |
| Gradle project caches | 🟢 | `.gradle` inside Gradle projects |
| `node_modules` of inactive projects | 🟡 | Project unchanged for the rule's number of days |
| Python environments of inactive projects | 🟡 | `.venv` / `venv`, same test |
| CocoaPods of inactive projects | 🟡 | `Pods`, same test |
| Installers in Downloads | 🟡 | `.dmg`, `.pkg`, … |
| Old downloads | 🟡 | In Downloads, not changed for 90 days |
| Large files not used in 6 months | 🟡 | 1 GB or more, not changed for 180 days |

- **"Inactive project"** is measured from the project's *own* files and git activity (`HEAD`, `index`, `logs/HEAD`, `FETCH_HEAD`), ignoring cache folders and `.git` internals. A project you committed to yesterday is active even if its files are old.
- An item matches only the **first** rule. Categories are sorted biggest first.
- 🔴 **Keep** is never a suggestion; it is what the guard says about protected items.
- The same rules colour the safety dot on every row in Files, Search and other lists.

### 5.6 Deleting: how important things are protected

This is the most important part of the design. Protection is **layered**; each layer works even if the one before it fails.

| # | Layer | Stops |
|---|-------|-------|
| 1 | **Suggestions skip protected items** | Protected items never appear in Clean up |
| 2 | **UI**: protected items cannot be selected; red dot and reason shown | Accidental selection |
| 3 | **Guard at prepare** (Rust): static rules + folder contents + running apps + open files | Anything protected, in use, or unverifiable |
| 4 | **Review modal** lists every item, size, and blocked items with reasons; **Explain** on each row | Surprises |
| 5 | **Confirm modal**; typing `DELETE` above 1,000 items or 10 GB, **enforced again in Rust** | Fast clicks, UI bugs |
| 6 | **Fingerprint check** at execute (device, inode, modified time, type) | The item changed or was replaced after review |
| 7 | **Guard again at execute**, with a fresh snapshot | An app opened the file in the meantime |
| 8 | **Trash, not delete**; logged with its Trash location | Regret: **Put back** for 30 days |
| 9 | **Development builds only simulate** deletes | Developer mistakes while testing |

What the guard protects:

- **Places**: `/System`, `/usr`, `/bin`, `/Library` system areas, `/Applications`, `/Users`, your home root folders (Desktop, Documents, Downloads, Library, Workspace, …), secrets (`~/.ssh`, `~/.gnupg`, `~/.aws`, `~/.kube`, `~/.npmrc`, Keychains, …), personal data (Mail, Messages, Calendars, Contacts, Notes, Photos, Music), cloud folders (iCloud Drive, `~/Library/CloudStorage`), TuezClean's own files, and folders you add in Settings.
- **Parents of protected places**: deleting `~/.config` would delete `~/.config/gh`, so `~/.config` is protected too.
- **Contents**: a folder is walked (no symlinks) before deletion. If anything inside is protected, a `.git` (source code), or a `.env` file (secrets), the whole folder is kept. Up to 3,000,000 entries are checked; beyond that it is kept as "cannot verify".
- **Source code**: anything inside a git project is kept, except rebuildable folders (`node_modules`, `target`, `build`, `dist`, `out`, `.cache`, `coverage`, other cache folders).
- **In use**: an app running from inside it, or any file inside open in an app.
- **When in doubt, keep.** If any check cannot complete (permission, timeout, odd path), the answer is "kept", never "allowed".

Cache folders are the one place where `.git` and `.env` inside do not block: a package's own `.git` inside `node_modules` is rebuilt by the package manager.

**The in-use check, designed for speed.** Asking `lsof` per folder took about 0.46 s *each*. Instead, one `ps` (running apps) and one system-wide `lsof` (all open files) run **once per delete** (~0.18 s), and every item is checked against that snapshot in memory, in parallel. Paths are compared in every form (firmlinks like `/System/Volumes/Data/Users` vs `/Users`, and symlinks). `lsof` has a 20 s limit; if it runs out, items are kept.

**Trash** uses macOS's own `NSFileManager.trashItemAtURL`, the same as Finder. It returns the item's new location, which is what makes **Put back** possible.

### 5.7 Undo (History)

Each removal or move is logged with where it was and where it went. **Put back** moves it from the Trash to its original place, only if nothing now exists there (never overwrites). Entries expire after 30 days.

### 5.8 Duplicates

1. **Same size** groups come from the index (an indexed query). Files of different sizes cannot be duplicates, so most files are never read.
2. Hard links and online-only files are excluded (hard links are the same file; online-only files would download).
3. **Edge check**: read the first and last 64 KB of each candidate. Most non-duplicates differ here, after reading only 128 KB.
4. **Full check** in 256 KB chunks only when the edges match. Byte-for-byte equal = duplicate. (No hashing: comparing two files directly reads each byte once and has no collision risk.)
5. A **read budget** (30 GB) stops runaway reading; the UI says when it was reached.
6. Results are **cached per scan**; **Check again** forces a new check. The job uses its **own database connection**, so other screens are never blocked while it runs.
7. Protected copies are shown but cannot be selected, and the UI always keeps at least one copy.

### 5.9 Google Drive matching (no sign-in)

Google Drive for desktop shows every Drive file in a local folder, mostly as online-only placeholders. TuezClean reads only their **metadata** (name, size, flags) and matches files elsewhere on the Mac by name and size (10 MB and up). Contents are compared only if the Drive copy is already downloaded. Placeholders are **never opened** (that would download them), and files inside the Drive folder are never offered for deletion (that would delete them from Drive). Matches without a content check are labelled "likely".

### 5.10 Organize

Proposes moves only; nothing changes until you confirm. A file directly in Downloads or Desktop may move only into a type folder of the same place (Installers, Images, Documents, Videos, Audio, Archives, Code, Other). Moves never overwrite, go through the guard, and are logged for undo. Empty folders can go to the Trash. Code projects and deeply nested folders are listed, never moved.

### 5.11 Developer tools

Each cleaner runs the tool's **own** command (`npm cache clean`, `pnpm store prune`, `brew cleanup`, `docker system prune`, `xcrun simctl delete unavailable`, `ollama rm`, …) with a **fixed argument list shown before it runs**. Commands run without a shell (no injection), time out after 15 minutes, and keep the last 4,000 characters of output. Apps opened from Finder do not get your terminal's `PATH`, so tools are found in Homebrew, nvm, Volta, Bun, Cargo and similar folders.

### 5.12 Monitor, alerts and trend

- Every **30 minutes**, and right after a scan, a cleanup or a settings change, one cheap call reads free space.
- **Below 20 %** free: alert; **below 10 %**: critical alert (both configurable). At most one reminder a day; snooze is respected.
- **Big new file** (5 GB or more by default, set in Settings) in your home folder: one alert per file, driven by FSEvents, not polling.
- **Weekly digest** notification.
- **Trend**: one sample per day kept for a year, drawn as a chart.
- All alert decisions are **pure functions** (no I/O) with unit tests for every threshold and timing rule.

### 5.13 Explain and AI

**What the AI does:** it writes a plain-language answer to "what is this, what breaks if I delete it, how do I get it back".
**What the AI does not do:** it never decides, selects, or deletes anything. Its "level" is shown as a hint; the guard alone decides.

```mermaid
flowchart LR
  E["Explain clicked"] --> P["1. Protected?<br/>guard reason"]
  E --> R["2. TuezClean rule<br/>title, reason, restore"]
  E --> A{"3. Ask AI on?"}
  A -- no --> N["note: turn on in Settings"]
  A -- yes --> B["Prompt: path + names/sizes<br/>of up to 20 largest items"]
  B --> O["Ollama<br/>127.0.0.1:11434"]
  B --> C["Cloud provider<br/>HTTPS, key from Keychain"]
  O --> F["Answer in 6 labelled lines<br/>LEVEL WHAT RISK BREAKS SAFE RESTORE"]
  C --> F
```

| Provider | Default model | Transport | Data leaves the Mac? |
|----------|---------------|-----------|----------------------|
| Ollama | Your choice | Plain HTTP to `127.0.0.1` (std library client) | No |
| Google Gemini | `gemini-flash-lite-latest` | HTTPS via `/usr/bin/curl` | Yes, path with `~` + names + sizes |
| OpenAI | `gpt-5-mini` | HTTPS via `/usr/bin/curl` | Same |
| Anthropic Claude | `claude-haiku-5-5` | HTTPS via `/usr/bin/curl` | Same |
| xAI Grok | `grok-4-fast-non-reasoning` | HTTPS via `/usr/bin/curl` | Same |

- **Never sent**: file contents, your user name (home shown as `~` for cloud providers), API keys anywhere except the provider's own header.
- **API keys** live in the macOS Keychain under TuezClean's own service name. The UI can only ask "is a key saved?"; the key itself never comes back from Rust.
- **Key never in the process list**: curl gets the whole request, key included, on **stdin** as a config file. `--proto =https` blocks anything but HTTPS. 60 s timeout.
- **Why curl and not an HTTP library**: macOS ships curl with the system TLS stack. Using it adds **0 bytes** to the app instead of a TLS library (~1–2 MB).
- Small, fast models are the defaults because the answer is six short lines. Users can type another model name if a provider retires one.
- Failures (no key, wrong key, quota, offline, timeout) become a plain note in the dialog; TuezClean's own information still shows.

---

## 6. What happens when the disk changes

**Example: a 10 GB file or folder suddenly appears.**

| When | What happens | Data source |
|------|--------------|-------------|
| Within ~1 s | If it is in your home folder and at least the big-file size (5 GB by default), **one alert** ("A big new file appeared") | FSEvents (live) |
| Within ~3 s | It appears in **Recents** | FSEvents → Spotlight (live) |
| Immediately when you open its folder | **Files** shows it with its real size (files) | Live listing |
| Next check (≤ 30 min, or right after a scan, cleanup or settings change) | **Free space** and low-space alert update | Live from macOS |
| After the **next scan** | Overview map, folder totals, biggest files, search, suggestions and duplicates include it | Index |

**And if something is deleted outside TuezClean?** Suggestions check that each item still exists before showing it; deletes check the live disk; a missing item is reported as "no longer exists" and skipped. A stale index can make a number out of date, but it can never cause a wrong delete.

**Why not update the index live?** Keeping 2.6 M folder totals exactly right on every file event means re-adding sizes up the whole tree for each change, plus handling renames, moves and lost events. A full rescan is 43 s, needs no special cases, and cannot drift. That is the trade-off chosen for now; incremental updates from FSEvents are a possible future improvement.

---

## 7. Concurrency: deadlocks and race conditions

### 7.1 Shared state and its locks

| State | Lock | Held for |
|-------|------|----------|
| Index reader (for quick queries) | Mutex | One query |
| Long jobs (duplicates, Drive) | **No shared lock**: they open their own read-only connection | — |
| Guard rules | RwLock: many readers, one writer | One path check (read); a settings change (write) |
| Delete plans | Mutex | Insert or take one plan |
| Settings, action log | Mutex | Copy or replace the whole value |
| Running scan | Mutex holding an `Option` | Start / finish |
| Scan progress, cancel flag | **Atomics** (no lock) | — |
| Duplicates / Drive results cache | Mutex | Read or store one result |

### 7.2 How deadlocks are avoided

- **Short critical sections.** Locks are held for one query or one check, never across slow work like walking a folder, running `lsof`, or calling an AI.
- **No lock is held while waiting for another process or the network.**
- **Long jobs don't share the index lock.** Early on, a duplicate check held the shared index connection and the guard lock for its whole run, and other screens froze ("Finding things to clean…"). It was fixed by giving long jobs their own read-only SQLite connection and checking protection **per file** with a lock held only for that call.
- **Fixed lock order** where two are needed: index reader first, then guard, never the reverse.
- **Poisoned locks recover.** If a thread panics while holding a lock, the next user takes the data instead of crashing the app.
- **SQLite readers are read-only** and the writer works on a different file, so readers and the scan never wait on each other's database locks.
- **Child processes can't block TuezClean.** Output from `lsof`, `curl` and others is read on separate threads (a full pipe would otherwise stall the child), and each has a timeout after which it is killed.

### 7.3 How races are handled

| Race | Protection |
|------|-----------|
| File changes between review and delete (time-of-check vs time-of-use) | Fingerprint (device, inode, modified time, type) compared right before acting; changed items are skipped |
| An app opens a file after review | Guard runs again at execute with a fresh `ps`/`lsof` snapshot |
| Same delete confirmed twice (double click) | A plan is **single-use**: execute removes it from the map first |
| Old review left open | Plans expire after 15 minutes |
| Two scans at once | `running` slot: the second request is refused |
| Reading the index while a new one is written | The scan writes a temp file; the swap is an atomic rename; readers reopen afterwards |
| Crash while writing settings / log / trend | Temp file + rename: old or new, never half |
| Put back onto a path that is now taken | Refused; never overwrites |
| Organizer move onto an existing file | Refused; never overwrites |
| Slow AI answer arrives after you opened another item | The UI ignores answers that don't match the item currently shown |
| Settings changed while a check runs | Protected-path changes take the guard's write lock; checks in progress finish with the old rules, the next check uses the new ones |
| Cancel during a scan | One atomic flag; walkers stop; temp index discarded; old index stays |

---

## 8. Why it is fast

| Technique | Where | Effect |
|-----------|-------|--------|
| Metadata only (`lstat`), no file opens | Scan | Reading 2.6 M items takes 43 s; nothing is downloaded |
| All CPU cores (work-stealing pool) | Scan | SSD queues stay busy |
| Walker and SQLite writer on separate threads, bounded queue | Scan | Disk and database work overlap; flat memory |
| 50,000 rows per transaction; no journal on the temp file; indexes built once | Index write | Bulk insert speed |
| Folder totals added during the scan | Index | Any folder's size is one row lookup |
| Composite index `(parent_id, size DESC)`, partial index on file sizes | Index | Biggest children / files without sorting |
| Summarized cache folders | Index | ~4× smaller index, faster everything |
| Last index opened at launch | Startup | Data on screen at once |
| Live listing + sizes from the index | Files | Real folder sizes instantly |
| Spotlight instead of a disk walk | Recents | Instant across the home folder |
| FSEvents with a 3 s merge window | Recents, alerts | 0 % CPU when nothing changes |
| One `ps` + `lsof` snapshot per delete, items checked in parallel | Delete | 0.46 s per folder → 0.18 s total |
| Same-size groups, 128 KB edge check, direct byte compare | Duplicates | Most files never read; no hashing cost |
| Own DB connection for long jobs; results cached per scan | Duplicates, Drive | Other screens stay responsive |
| Virtualized lists (only visible rows rendered) | UI | 100,000-item folders scroll smoothly |
| One 30-minute timer | Monitor | Negligible background cost |

---

## 9. Resource use: CPU, GPU, RAM, disk

| State | CPU | RAM | GPU |
|-------|-----|-----|-----|
| Idle in the menu bar, window closed | ~0 % (threads asleep, no polling) | Target < 120 MB including the WebView helpers | None |
| Window open, browsing | Brief spikes per click (one SQLite query, one folder listing) | WebView grows with the open screen; lists are virtualized | Normal WebView drawing (Core Animation) |
| Full scan | High for ~45 s, spread over all cores | Bounded: at most 256 batches of rows queued; hard-link set only for files with more than one link | None |
| Delete check | Short spike (`ps` + `lsof`, ~0.2 s) | Snapshot of open file paths, freed afterwards | None |
| Duplicate check | Disk reads (up to the 30 GB budget), one core | Two 256 KB buffers per comparison | None |
| Explain with Ollama | TuezClean ~0 %; the **Ollama** process does the work | TuezClean unchanged; Ollama loads the model | Ollama uses the GPU (Metal), not TuezClean |
| Explain with a cloud provider | One short `curl` process | Negligible | None |

TuezClean itself never uses the GPU for computing. The idle target is from PLAN.md and should be measured on your Mac:

```sh
# RAM (resident, in KB) and CPU of TuezClean and its WebView helpers
ps -axo rss,%cpu,comm | grep -i -E "tuezclean|WebKit" | grep -v grep

# Live view
top -pid $(pgrep -x tuezclean)
```

Disk: the app is 7.2 MB; the data folder is the index (~89 bytes per item; 237 MB for 2.6 M items) plus a few KB of JSON.

---

## 10. App size: why 7.2 MB

| Part | Size | Why small |
|------|------|-----------|
| Rust binary (core + SQLite + embedded UI) | 7.1 MB | Release build with LTO, one codegen unit, `opt-level 3`, `panic = abort`, symbols stripped |
| UI (React, Tailwind, app code) | 368 KB JS + 22 KB CSS, inside the binary | Few dependencies; Tailwind ships only used classes |
| Web engine | 0 MB | Uses macOS's built-in WebView (an Electron app ships ~150 MB of Chromium) |
| TLS / HTTP library | 0 MB | Ollama via a tiny std-library client; cloud AI via the system curl |
| Icons and metadata | Small | |

Rust dependencies are few and deliberate: Tauri, rusqlite, rayon, notify, serde, objc2 (Trash), security-framework (Keychain), thiserror, log. Unsafe code is denied in the crate (`unsafe_code = "deny"`); macOS APIs are called through safe bindings.

---

## 11. Failure handling

| Failure | Result |
|---------|--------|
| Crash or quit during a scan | Temp index deleted on next scan; the previous index is still used |
| Index file damaged | "The index is damaged. Run a new scan." |
| Folder unreadable during a scan | Recorded, counted, listed with an explanation; scan continues |
| Settings file unreadable | Defaults are used; a valid save replaces it |
| `ps` / `lsof` fails or times out | Items are kept ("could not confirm nothing is using it") |
| Folder too big to verify (> 3 M entries) | Kept |
| Trash fails for one item | That item is reported; others continue |
| Cleaner command hangs | Killed after 15 minutes; output shown |
| AI unavailable, wrong key, quota, offline | Plain note in the Explain dialog; TuezClean's own facts still shown |
| Lost Full Disk Access | Onboarding screen with the steps |

Every error the UI sees has a `kind` and a plain-language `message`.

---

## 12. Security and privacy summary

- No telemetry, no accounts, no analytics.
- No network unless you turn on Ask AI. Ollama stays on the Mac; cloud providers are opt-in, HTTPS only, with a warning in Settings.
- Only paths, names and sizes are ever sent to an AI; never file contents.
- API keys in the Keychain; never in files, logs, the UI or command lines.
- Child processes run without a shell, with fixed arguments.
- Online-only cloud files are never opened; files inside cloud folders are never deleted.
- Code-level: Rust with `unsafe` denied; strict TypeScript; lint, format, type, and test gates with zero warnings.

---

## 13. Limits and trade-offs

| Choice | Benefit | Cost |
|--------|---------|------|
| Snapshot index instead of live totals | Simple, exact, fast queries | Totals are as old as the last scan (43 s to refresh) |
| Summarized cache folders | 4× smaller index | Files inside them are not searchable from the index |
| Byte compare instead of hashes | No collision risk, no hash cost | A file in several groups may be read more than once |
| System curl for cloud AI | 0 bytes added, system TLS | Depends on `/usr/bin/curl` (present on every Mac) |
| "When in doubt, keep" | Nothing important is lost | Sometimes a safe item is kept and you must remove it in Finder |
| Self-signed build | No Apple account needed | Downloaders must click "Open Anyway" once |
| Apple silicon only | Smaller build | Intel Macs not supported |

Possible next steps: incremental index updates from FSEvents, a universal (Intel + Apple silicon) build, notarized releases, Google sign-in for exact Drive matching (phase 9).

---

## 14. Code map (for contributors)

| Area | Folder |
|------|--------|
| UI screens / shared components / IPC client | `src/views`, `src/components`, `src/lib/ipc.ts` |
| Tauri command handlers (thin) | `src-tauri/src/commands` |
| Scan, index | `src-tauri/src/scanner`, `scan_job.rs`, `index/` |
| Guard, runtime probe | `src-tauri/src/safety` |
| Delete, Trash, moves, undo log | `src-tauri/src/actions` |
| Rules → suggestions | `src-tauri/src/classifier`, `resources/rules.json` |
| Files, Recents, Spotlight, FSEvents | `src-tauri/src/files` |
| Duplicates, Drive | `src-tauri/src/duplicates` |
| Monitor, alerts, trend | `src-tauri/src/monitor` |
| Explain, AI providers, curl transport | `src-tauri/src/explainer` |
| Keychain, firmlinks, volume capacity | `src-tauri/src/platform` |
| Old-name data copy | `src-tauri/src/migrate.rs` |

Tests: Rust unit tests in each module, integration tests in `src-tauri/tests` (temporary folders only), UI tests next to each view. `pnpm gates` runs all of them plus lint, format, type checks and the app build.
