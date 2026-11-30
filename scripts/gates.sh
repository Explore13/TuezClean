#!/usr/bin/env bash
# Definition of done: every gate must pass with zero warnings. Stops at the first failure.
set -euo pipefail
cd "$(dirname "$0")/.."

# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"

MANIFEST=src-tauri/Cargo.toml

step() { printf '\n\033[1m== %s\033[0m\n' "$1"; }

step "Lint (UI)";          pnpm lint
step "Format (UI)";        pnpm format:check
step "Type check (UI)";    pnpm typecheck
step "Lint (Rust)";        cargo clippy --manifest-path "$MANIFEST" --all-targets -- -D warnings
step "Format (Rust)";      cargo fmt --manifest-path "$MANIFEST" --check
step "Test (UI)";          pnpm test
step "Test (Rust)";        cargo test --manifest-path "$MANIFEST"
step "Build (app)";        bash scripts/build-app.sh

printf '\n\033[32mAll gates passed.\033[0m\n'
