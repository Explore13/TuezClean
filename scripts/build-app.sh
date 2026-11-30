#!/usr/bin/env bash
# Build DiskPilot.app, signed with the local self-signed certificate when available.
# A stable signature keeps the Full Disk Access permission granted across rebuilds.
set -euo pipefail
cd "$(dirname "$0")/.."

# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"

IDENTITY="DiskPilot Local Signing"

if security find-identity -p codesigning 2>/dev/null | grep -q "\"$IDENTITY\""; then
  export APPLE_SIGNING_IDENTITY="$IDENTITY"
  echo "Signing with \"$IDENTITY\"."
else
  export APPLE_SIGNING_IDENTITY="-"
  echo "WARNING: certificate \"$IDENTITY\" not found — signing ad-hoc."
  echo "         macOS may ask for Full Disk Access again after each rebuild."
  echo "         Create the certificate once: see README.md → Signing."
fi

pnpm tauri build

APP="src-tauri/target/release/bundle/macos/DiskPilot.app"
codesign --verify --deep --strict "$APP" 2>/dev/null && echo "Signature verified." \
  || echo "NOTE: signature not trusted by Gatekeeper (expected for local signing)."
du -sh "$APP" | awk '{print "App size: " $1}'
echo "Built: $APP"
