<p align="center">
  <img src="assets/app-icon.png" alt="TuezClean logo" width="128" height="128">
</p>

<h1 align="center">TuezClean</h1>

<p align="center">
  See where your Mac's storage went and free it up safely.<br>
  A small, fast menu bar app for Apple silicon Macs on macOS 26+, built with Tauri 2, Rust and React.
</p>

<p align="center">
  <img alt="macOS 26+" src="https://img.shields.io/badge/macOS-26%2B-blue">
  <img alt="Apple silicon only" src="https://img.shields.io/badge/Apple%20silicon-only-blue">
  <img alt="Tauri 2" src="https://img.shields.io/badge/Tauri-2-blue">
  <img alt="Rust" src="https://img.shields.io/badge/core-Rust-blue">
  <img alt="React 19" src="https://img.shields.io/badge/UI-React%2019-blue">
  <img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue">
  <img alt="App size" src="https://img.shields.io/badge/app%20size-~7%20MB-blue">
</p>

---

## Why

Mac storage disappears into caches, `node_modules`, Xcode data, old downloads and forgotten projects. Finder can't show folder sizes, and most cleaner apps delete too much or explain too little.

TuezClean scans the whole disk in seconds, shows what is taking space with the full path, and suggests what is safe to remove. Nothing important can ever be deleted, and everything goes to the Trash with undo.

## Features

| | |
|---|---|
| **Overview** | Disk map (treemap) of the whole Mac, biggest folders and files, real sizes that match Finder |
| **Files** | Minimal file manager with real folder sizes, hidden files toggle, path bar, Quick Look, keyboard navigation |
| **Recents** | Recently opened, added, created or modified files across your home folder; updates live |
| **Clean up** | Suggestions in three levels: 🟢 safe, 🟡 review, 🔴 keep. Build caches, inactive `node_modules`, installers, old downloads, large unused files |
| **Developer tools** | Runs each tool's own clean command (npm, pnpm, yarn, Docker, Xcode, simulators, Homebrew…) and removes Ollama models |
| **Duplicates** | Byte-identical duplicate files, plus files on this Mac that are already in Google Drive, without downloading anything |
| **Search** | Search every file, including hidden ones, with size, date and kind filters |
| **Organize** | Tidy Downloads and Desktop into type folders, find empty folders and deeply nested folders; every move can be undone |
| **Explain** | "What is this?" for any file or folder: TuezClean's own rules, plus an optional AI answer on what breaks if you delete it. Pick Ollama (on this Mac) or Google Gemini, OpenAI, Anthropic Claude or xAI Grok with your own API key |
| **Alerts** | Menu bar status, alerts below 20% / 10% free space, big new file alerts, weekly digest, free-space history chart |
| **History** | Every delete and move is logged; Trash items can be put back for 30 days |

## Safety first

TuezClean is built around one rule: **it must never break your Mac or lose your work.** See [SAFETY.md](SAFETY.md) for the full contract.

- **Protected items are blocked in the Rust core**, not just hidden in the UI: system folders, your home root folders, keys and secrets (`~/.ssh`, `.env` files…), Photos/Music libraries, cloud folders, source code in git projects, running apps and open files.
- **Two confirmations** for every delete. Large deletes require typing `DELETE`, enforced again in Rust.
- **Checked twice**: when the delete is prepared and again right before it runs. Anything that changed since you reviewed it is skipped.
- **Trash by default** with undo. Developer builds only simulate deletes.
- **Never downloads cloud files**: online-only (iCloud / Google Drive) placeholders are never opened.
- **Private**: no telemetry. The only network use is the optional AI in Explain: Ollama on this Mac by default, or a cloud provider you choose. It receives the item's path (home folder shown as `~` for cloud providers) and names and sizes, never file contents. API keys are stored in the macOS Keychain.

## Requirements

- macOS 26 or later
- Apple silicon Mac (M1 or newer). Intel Macs are not supported by the current build.
- To build: Rust (stable), Node 24+, pnpm 11+
- Optional, for AI explanations: [Ollama](https://ollama.com), or an API key from Google Gemini, OpenAI, Anthropic or xAI

## Install

Download the latest `.dmg` from the [Releases](../../releases) page, then:

1. Needs an Apple silicon Mac (M1 or newer) with macOS 26 or later.
2. Open the DMG and drag **TuezClean** into **Applications**.
3. Open TuezClean. macOS will block it because the app isn't signed by Apple.
4. Go to **System Settings → Privacy & Security**, scroll down, and click **Open Anyway**. Confirm.
   If that doesn't work, run this in Terminal: `xattr -dr com.apple.quarantine /Applications/TuezClean.app`
5. In TuezClean, click **Open System Settings** and turn on **Full Disk Access** for TuezClean.
6. TuezClean lives in the menu bar (top right). Closing the window keeps it running.

**Updating from DiskPilot** (the app's old name): settings, History, alert state, free-space history and the last scan are copied over automatically on first launch. Turn on Full Disk Access again for TuezClean. The old data folder is left untouched.

### AI explanations (optional)

Settings → **Ask AI** → turn on **Use AI in “Explain”** and pick a provider:

| Provider | Default model (small and fast) | Needs |
|----------|-------------------------------|-------|
| Ollama (on this Mac) | Any model you have installed | [Ollama](https://ollama.com) running |
| Google Gemini | `gemini-flash-lite-latest` | API key |
| OpenAI | `gpt-5-mini` | API key |
| Anthropic Claude | `claude-haiku-5-5` | API key |
| xAI Grok | `grok-4-fast-non-reasoning` | API key |

Paste the key, click **Save key** (stored in the macOS Keychain), then **Test**. You can type another model name if a provider retires the default.

## Build from source

```sh
# Rust (if not installed)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

pnpm install
pnpm tauri dev        # run with hot reload
pnpm app:build        # build TuezClean.app
```

Built app: `src-tauri/target/release/bundle/macos/TuezClean.app`

### First run

1. Open `TuezClean.app`. The window opens and the menu bar icon appears (no Dock icon).
2. Click **Open System Settings** and turn on TuezClean under **Full Disk Access**.
3. Return to TuezClean; it checks again automatically. If it still says not allowed, use **Quit & Reopen**.
4. Closing the window keeps TuezClean in the menu bar. Left-click the icon to reopen; right-click → **Quit TuezClean** to quit.

### Signing (one time, no Apple account needed)

macOS ties Full Disk Access to the app's signature. A local self-signed certificate keeps it stable across rebuilds. It never leaves your Mac and is unrelated to any Apple Developer account.

1. Open **Keychain Access** → **Keychain Access → Certificate Assistant → Create a Certificate…**
2. Name: `TuezClean Local Signing` · Identity Type: **Self-Signed Root** · Certificate Type: **Code Signing** → **Create**.
3. Check: `security find-identity -p codesigning` lists `TuezClean Local Signing`.

`pnpm app:build` uses it automatically. Without it, the app is signed ad-hoc and macOS may ask for Full Disk Access again after each rebuild.

## Commands

| Task | Command |
|------|---------|
| Install dependencies | `pnpm install` |
| Run in development (hot reload) | `pnpm tauri dev` |
| All gates (lint, format, typecheck, tests, build) | `pnpm gates` |
| Build the app only | `pnpm app:build` |
| UI tests | `pnpm test` |
| Rust tests | `cargo test --manifest-path src-tauri/Cargo.toml` |
| Benchmark scan speed (read-only) | `cargo run --release --manifest-path src-tauri/Cargo.toml --example bench_scan -- <folder>` |
| Regenerate icons | `python3 -I scripts/generate-icons.py assets && pnpm tauri icon assets/app-icon.png -o src-tauri/icons` |

If `pnpm tauri dev` says `cargo` is not found, open a new terminal or run `source ~/.cargo/env`.

## How it works

A Rust core scans the disk in parallel (metadata only), stores the result in a SQLite index, and answers every screen from that index. The React UI talks to it through typed Tauri commands. Every delete or move passes through one safety guard.

Full details, data flow and optimizations: **[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)**.

## Project status

| Phase | Scope | Status |
|-------|-------|--------|
| 0 | App shell, menu bar, Full Disk Access onboarding, signing, gates | Done |
| 1 | Scanner, SQLite index, disk map | Done |
| 2 | File manager and Recents | Done |
| 3 | Clean-up rules, safety guard, double-confirmed delete, undo | Done |
| 4 | Storage alerts, weekly digest, open at login | Done |
| 5 | Developer-tool cleaners | Done |
| 6 | Duplicates and Google Drive matching (local folder, no sign-in) | Done |
| 7 | Search and Organize | Done |
| 8 | AI explanations, inactive projects, free-space history | Done |
| 9 | Optional Google sign-in for exact Drive matching | Planned |

The detailed plan is in [PLAN.md](PLAN.md).

## Releasing

How to build the DMG and publish it on GitHub Releases or Google Drive: **[RELEASING.md](RELEASING.md)**.

## Contributing

1. Read [SAFETY.md](SAFETY.md) first. It overrides everything else.
2. Keep changes small and tested. Tests use temporary folders only, never real user files.
3. Run `pnpm gates` before sending changes. It must pass with no warnings.

Agent and coding rules for this repository are in [CLAUDE.md](CLAUDE.md).

## License

[MIT](LICENSE) © 2026 Surya Ghosh
