**Repo:** TuezClean — macOS 26+ menu bar app (Tauri 2: Rust core + React 19/TypeScript/Tailwind UI, SQLite via rusqlite, pnpm) for storage insight and safe cleanup.

# TuezClean — working rules for every agent and developer

## Read first

1. `SAFETY.md` — **mandatory.** Never remove any file or folder; never test against real data; protected items the app must block. Read before every task.
2. `PLAN.md` — product plan, architecture, phases, decisions. Work happens only as a phase task from it, in order.
3. Priority if documents disagree: `SAFETY.md` > `CLAUDE.md` > `PLAN.md`. If you need a decision that is not in either, ask. Do not guess.

## Mandatory rules

1. Do not assume anything. If you have any question, ask.
2. Do not spawn sub-agents or background agents. Work in the main thread / main session.
3. Use the caveman plugin to reduce token usage.
4. After completing a task, run build, type check, lint, and tests (see **Gates**). All must pass.
5. Do not touch anything outside the feature being worked on.
6. If a change could break any other section or feature, ask before doing it.
7. Do not push code.
8. If a task is unclear, ask one short question first. Do not guess.
9. Final report in 5 lines or less: files changed, commands run, pass/fail, open doubts.

## Product laws (non-negotiable)

- **Never auto-delete or auto-move.** Every delete/move needs an explicit user click and a confirmation listing the exact paths.
- **Protected items cannot be deleted.** 🔴 Keep items (source code, `.git`, Documents, Desktop work files, Photos/Mail libraries, Keychains, `~/.ssh`, `~/.oci`, `.env*`, `/System`, `/usr`, running app bundles, files currently open) are blocked in code, not just hidden in UI. Any attempt shows an **alert** explaining why it is protected. No bulk action may include them.
- **Double confirmation for every delete:** review modal (all paths + sizes) then confirm modal; `Cancel` is always default; type `DELETE` for permanent or large actions.
- **Trash by default.** Permanent delete is a separate, explicit option. Every action goes to the action log with undo.
- **Google Drive folder:** never delete files inside `~/Library/CloudStorage/GoogleDrive-*`; only offer "make online-only". Never read dataless (online-only) placeholders — that triggers downloads.
- **Privacy:** no telemetry, no network calls except the optional AI in Explain (local Ollama at `localhost:11434`, or a cloud provider the user picks, see SAFETY.md). Google sign-in is out of scope until explicitly requested (Phase 9).
- **Low-storage alert threshold:** < 20% free (configurable), critical < 10%.

## Engineering rules

- **SOLID.** Single-responsibility modules; depend on traits/interfaces, not concrete types (e.g. `DriveSource`, `Cleaner`, `Trasher`, `FileIndex`); inject dependencies; open for new rules/cleaners via data (`rules.json`) and new trait impls, not edits to core.
- **Layering:** UI never touches the file system. UI → typed IPC client (`src/lib/ipc.ts`, the only file that calls Tauri) → Rust `commands/` (thin) → services. Every delete/move goes through `safety::Guard`, the single choke point.
- **Latest stable versions only:** Rust stable (edition 2024), Tauri 2, React 19, TypeScript strict (`strict`, `noUncheckedIndexedAccess`), Tailwind 4. No deprecated APIs. No UI component libraries — own minimal components.
- **Rust:** no `unwrap()`/`expect()`/`panic!` outside tests; errors via `thiserror` and returned to UI as typed errors. No `unsafe` except the minimal `objc2` calls, each commented.
- **TypeScript:** no `any`, no non-null `!` assertions, no `@ts-ignore`.
- **Lightweight and optimized:** app < 20 MB, idle RAM < 120 MB (incl. WebView), idle CPU ~0% (FSEvents, no polling), first full scan of 1 TB < 60 s, app start to UI < 0.5 s. Never block the UI thread or Tauri main thread with I/O; long work runs on background threads with progress events. Lists over 200 rows are virtualized. Measure before and after any performance-related change.
- **Minimal dependencies.** Only the approved list in `PLAN.md` §3. Adding any other package needs approval first.
- Errors are typed and surfaced to the user in plain language.

## UI rules

- **Minimal:** only what helps the user decide and act. No decoration, no extra screens.
- **Consistent:** one set of spacing, typography, and colour tokens (Tailwind theme); system font (`-apple-system`); macOS-like controls; light + dark mode following the system. Safety colours are fixed: 🟢 safe, 🟡 review, 🔴 keep.
- **Easy to understand:** every item shows plain-language reason, size, full path, and actions (Trash / Reveal in Finder / Copy path).
- Reuse existing views/components before creating new ones.

## Testing rules

- Every feature ships with tests: `cargo test` (Rust unit + integration) and Vitest (UI logic + components). Bug fixes start with a failing test.
- Must cover: classifier rules (each 🟢/🟡/🔴 rule), protected-path blocking, Trash/undo, scanner size accuracy vs `du` on a fixture tree, Drive matcher (no placeholder reads), alert thresholds.
- File-system tests run on temporary fixture directories only. Tests never touch real user files.

## Gates (definition of done)

Run from the repo root. All must pass with zero warnings:

- Lint: `pnpm lint` (ESLint) and `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` and `cargo fmt --manifest-path src-tauri/Cargo.toml --check`
- Type check: `pnpm typecheck` (`tsc --noEmit`) — Rust is type-checked by clippy/build
- Test: `pnpm test` (Vitest) and `cargo test --manifest-path src-tauri/Cargo.toml`
- Build: `pnpm tauri build`
- Shortcut: `pnpm gates` runs all of the above in order.

A task is done only when all gates pass. "It ran once" is not a check.

## Commits

Local git only. One commit per finished phase (gates green first). Imperative title ≤ 70 chars, body explains why. **No AI co-author / "Generated with" lines.** Never push.
