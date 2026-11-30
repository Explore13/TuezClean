# DiskPilot

Storage insight and safe cleanup for macOS 26+. Menu bar app built with Tauri 2 (Rust core, React/TypeScript UI).

Read first: [SAFETY.md](SAFETY.md) → [CLAUDE.md](CLAUDE.md) → [PLAN.md](PLAN.md).

## Requirements

- macOS 26+
- Rust (stable): `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`
- Node 24+ and pnpm 11+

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

Built app: `src-tauri/target/release/bundle/macos/DiskPilot.app`

## Signing (one time, no Apple account)

macOS ties Full Disk Access to the app's signature. A local self-signed certificate keeps it stable across rebuilds. It is unrelated to any Apple Developer account and never leaves this Mac.

1. Open **Keychain Access** → menu **Keychain Access → Certificate Assistant → Create a Certificate…**
2. Name: `DiskPilot Local Signing` · Identity Type: **Self-Signed Root** · Certificate Type: **Code Signing** → **Create**.
3. Check: `security find-identity -p codesigning` lists `DiskPilot Local Signing`.

`pnpm app:build` uses it automatically. Without it, the build is signed ad-hoc and macOS may ask for Full Disk Access again after each rebuild.

## First run

1. Open `DiskPilot.app`. The window opens and the menu bar icon appears (no Dock icon).
2. Follow the screen: **Open System Settings** → turn on DiskPilot under Full Disk Access.
3. Return to DiskPilot; it re-checks automatically. If it still says not allowed, use **Quit & Reopen**.
4. Closing the window keeps DiskPilot in the menu bar. Left-click the icon to reopen; right-click → **Quit DiskPilot** to quit.
