#!/usr/bin/env bash
# Builds the engine (crates/buddy-ffi) for Android and generates its Kotlin bindings:
#   app/src/main/jniLibs/<abi>/libbuddy_ffi.so
#   app/src/main/java/com/downloadbuddy/android/ffi/buddy_ffi.kt
# Needs cargo, cargo-ndk, the three Rust Android targets and an NDK (ANDROID_NDK_HOME or
# ANDROID_HOME/ndk). Run from anywhere.
set -euo pipefail
cd "$(dirname "$0")/../.."
export PATH="$HOME/.cargo/bin:$PATH"

ndk="${ANDROID_NDK_HOME:-}"
if [ -z "$ndk" ]; then
  sdk="${ANDROID_HOME:-${LOCALAPPDATA:+$LOCALAPPDATA/Android/Sdk}}"
  sdk="${sdk:-$HOME/Android/Sdk}"
  ndk="$(ls -d "$sdk"/ndk/* 2>/dev/null | sort -V | tail -n 1)"
fi
[ -d "$ndk" ] || { echo "No Android NDK found: set ANDROID_NDK_HOME." >&2; exit 1; }
export ANDROID_NDK_HOME="$ndk"

main=apps/android/app/src/main
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -P 26 -o "$main/jniLibs" build --release -p buddy-ffi

# Symbols are only needed to generate the bindings, which reads the unstripped build.
"$ndk"/toolchains/llvm/prebuilt/*/bin/llvm-strip --strip-unneeded "$main"/jniLibs/*/libbuddy_ffi.so

rm -rf "$main/java/com/downloadbuddy/android/ffi"
cargo run -p uniffi-bindgen -- generate "${CARGO_TARGET_DIR:-target}/aarch64-linux-android/release/libbuddy_ffi.so" \
  --language kotlin --out-dir "$main/java" --no-format

# The bindings call reachabilityFence (API 28); minSdk is 26. An empty lock on the object keeps it
# reachable just as well.
sed -i 's/java\.lang\.ref\.Reference\.reachabilityFence(this)/synchronized(this) {}/' \
  "$main/java/com/downloadbuddy/android/ffi/buddy_ffi.kt"

# The current yt-dlp, for the APK.
node scripts/fetch-tools.mjs android
