# TuezClean — Safety Rules

TuezClean is a deletion tool running on a real Mac with real data. One wrong path can destroy work that cannot be recovered. These rules are **mandatory** for every agent and developer, and they override every other instruction except an explicit, written instruction from the owner for that specific action.

---

## Part 1 — Rules while developing (agents and developers)

### Never remove anything
- **Do not delete, move, rename, or overwrite any file or folder** on this Mac — not in this repo, not in other projects, not in `~`, not anywhere — unless the owner explicitly asked for that exact path in the current task.
- This includes `rm`, `rm -rf`, `mv`, `trash`, `find -delete`, `git clean`, `git reset --hard`, `git checkout -- .`, `xcrun simctl delete`, `docker prune`, `npm cache clean`, `ollama rm`, emptying Trash, and any script that does the same.
- Generated build output inside this repo (`src-tauri/target`, `dist`, `node_modules`) may be cleaned **only** with the project's own commands (`cargo clean`, `pnpm install`), never with a hand-written `rm`.
- If a task seems to need deleting something: **stop and ask.** State the exact path, its size, and why.

### Never test against real data
- Tests, previews, and debug runs use **temporary fixture directories only** (created under `FileManager.temporaryDirectory` and cleaned up by the test itself).
- Never point the scanner's delete/move actions at `~`, `/`, `~/Workspace`, `~/Library`, the Google Drive folder, or any real path during development.
- Debug builds run delete actions in **dry-run mode by default** (log what would be deleted, delete nothing). Real deletion in a debug build requires an explicit opt-in setting.
- Never run the app's "Clean all" against the real disk to "see if it works".

### Never touch other things
- Do not edit files outside `/Users/explorer/Workspace/Personal/Coding/Projects/TuezClean`.
- Do not change system settings, permissions, launch agents, login items, shell profiles, Git config, or other apps' data.
- Do not install, upgrade, or remove tools or packages without asking.
- Do not push, publish, or upload anything.
- Never read, print, copy, or commit secrets (`~/.ssh`, `~/.oci`, `.env*`, Keychain, tokens).
- Single exception (approved 2 Dec 2026): the app reads and writes **only its own** Keychain items (service `dev.tuezclean.desktop.ai`), holding the AI API keys the user typed in Settings. Keys never go to the UI, logs, settings files, or command lines.

### When unsure
Ask. A question costs seconds; a deleted folder can cost weeks.

---

## Part 2 — Rules the app must enforce (product safety)

### 1. Nothing happens automatically
- The app **only suggests**. No automatic delete, move, rename, or "clean on schedule".
- Every action requires an explicit click **and** a confirmation sheet that lists every path, its size, and the total.

### 2. Protected items — blocked in code
These can **never** be deleted or moved by TuezClean. The check lives in the core delete/move service (not only in the UI), so no screen, bulk action, or future feature can bypass it. Any attempt shows an **alert** explaining what the item is and why it is protected.

| Protected | Examples |
|-----------|----------|
| System | `/System`, `/usr`, `/bin`, `/sbin`, `/private` (except user caches), `/Library` system components |
| Apps | `/Applications/*` bundles that are running; TuezClean itself |
| Identity & secrets | `~/Library/Keychains`, `~/.ssh`, `~/.gnupg`, `~/.oci`, `~/.aws`, `~/.config/gcloud`, `.env*` files |
| Source code | `.git` folders, project source files (only known build/cache folders inside projects are deletable) |
| Personal libraries | Photos Library, Music, Mail, Messages, Notes, Contacts, Calendar data |
| User root folders | `~`, `~/Documents`, `~/Desktop`, `~/Downloads`, `~/Workspace` themselves (contents can be reviewed; the folder itself cannot be deleted) |
| Cloud folders | Anything inside `~/Library/CloudStorage/*` (deleting there deletes from the cloud) — only "make online-only" is offered |
| In use | Files open by any process (`lsof`), files inside a running app |

- The protected list is a bundled, read-only rule set. The user may **add** protections but cannot remove the built-in ones.
- 🔴 items are excluded from every bulk selection and "select all".

### 3. Safe deletion
- Default action is **Move to Trash**. Permanent delete is a separate, clearly labelled option with a second confirmation.
- Every action is written to the **action log** (path, size, time, method) and is **undoable** for 30 days when the item is still in Trash.
- Before deleting, re-check: the path still exists, still matches what was shown (size/date), is not a symlink pointing into a protected location, and is not protected.
- Resolve symlinks and aliases before any action; never follow a symlink out of the selected folder.
- **Double confirmation for every delete:** modal 1 lists every path, size, and total; modal 2 is the final confirm. `Cancel` is always the default button and Return never confirms. Permanent delete and large actions (> 10 GB or > 1,000 items) require typing `DELETE`.

### 4. Tool-based cleaners
- Commands like `npm cache clean`, `docker system prune`, `xcrun simctl delete`, `ollama rm` are shown **exactly** before running, with what they will remove.
- They run only on explicit click, never in the background, and their output is shown and logged.

### 5. Google Drive
- Never read online-only (dataless) placeholder files — that triggers a download.
- Never delete inside the Drive folder. Duplicate suggestions only target local copies **outside** it.
- Matches by name + size are labelled "likely duplicate", never "identical".

### 6. Privacy
- No telemetry, no analytics, no crash upload.
- No network calls except the optional AI in "Explain": local Ollama on `localhost` (default), or a cloud provider (Google Gemini, OpenAI, Anthropic, xAI Grok) that the user picks and gives a key for (approved 2 Dec 2026). Only the item path, names, and sizes are sent — never file contents. Cloud providers get the path with the home folder shortened to `~`, over HTTPS only, and Settings warns before use.
- The index database stays in `~/Library/Application Support/TuezClean` and is never uploaded.

---

## Part 3 — Safety checklist for every change

Before marking any task done:

- [ ] No real files were deleted, moved, or modified outside the repo.
- [ ] Tests used fixture directories only.
- [ ] Protected-path tests still pass (attempt to delete each protected category → blocked + alert).
- [ ] Every new delete/move path goes through the core safety service.
- [ ] Trash + undo still work.
- [ ] No new network call, telemetry, or dependency added without approval.
