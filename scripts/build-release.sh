#!/bin/sh
# Builds the desktop app, the native-messaging host and the test server in release mode.
# Usage: sh scripts/build-release.sh
set -e
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."
(cd apps/desktop && pnpm build)
cargo build --release -p download-buddy --features custom-protocol
cargo build --release -p buddy-host -p test-server -p buddy-cli
ls -l target/release/download-buddy.exe target/release/buddy-host.exe 2>/dev/null || ls -l target/release/download-buddy target/release/buddy-host
