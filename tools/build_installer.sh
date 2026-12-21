#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Build the release executable and the Ferrix installer (dist/Ferrix-Setup-<version>.exe).
# Needs Inno Setup 6 (winget install JRSoftware.InnoSetup).
# The release includes the Servo engine (phase 3); it needs the setup in docs/SERVO_SETUP.md.
# FERRIX_NO_SERVO=1 builds a WebView2-only installer instead.
cd "$(dirname "$0")/.." || exit 1
# Every dependency must have a license compatible with GPL-3.0 (deny.toml; cargo install cargo-deny).
cargo deny check licenses || exit 1
if [ -n "$FERRIX_NO_SERVO" ]; then
  cargo build --release || exit 1
else
  . tools/servo_env.sh
  cargo build --release --features servo-engine || exit 1
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
iscc=""
for c in "$LOCALAPPDATA/Programs/Inno Setup 6/ISCC.exe" "/c/Program Files (x86)/Inno Setup 6/ISCC.exe" "/c/Program Files/Inno Setup 6/ISCC.exe"; do
  [ -f "$c" ] && iscc="$c" && break
done
[ -z "$iscc" ] && iscc=$(command -v iscc)
[ -z "$iscc" ] && { echo "Inno Setup (ISCC.exe) not found"; exit 1; }
"$iscc" //Q "//DAppVersion=$version" installer/ferrix.iss || exit 1
ls -la dist/
