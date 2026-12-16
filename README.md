# Download Buddy

A fast, reliable download manager (IDM-style) built on one Rust engine.

- `crates/buddy-core` the engine (multi-connection downloads, work stealing, resume)
- `crates/buddy-cli` command-line front end: `buddy-cli get <url> -c 8 -o <dir>`
- `crates/test-server` local server that serves test files and misbehaves on demand
- `apps/desktop` Tauri 2 + React desktop app
- `apps/extension` Chrome and Firefox extension, plus a build for phone browsers
- `apps/android` Kotlin app that runs the engine through `crates/buddy-ffi`

## Develop

```powershell
cargo test --workspace          # engine tests (spins up the test server in-process)
cd apps/desktop
pnpm install
pnpm test                       # UI tests
pnpm tauri dev                  # run the app
pnpm tauri build                # installers (src-tauri/target or target/release/bundle)
```

Requirements: Rust (stable), Node + pnpm, and on Windows the MSVC Build Tools + WebView2.

## Release builds

On Windows, `powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1` runs the tests and
puts the installer, both browser extension zips, `buddy-cli.exe` and the Android APK in `release\`
(`-SkipAndroid` leaves the APK out). Quit Download Buddy from its tray icon first.

The macOS (Apple Silicon and Intel) and Linux (deb, rpm, AppImage) installers are built by the
`release` workflow on GitHub; download them from the run's "Artifacts". The macOS app has no Apple
developer signature, so on first start open it from System Settings > Privacy & Security > Open Anyway.

## Video sites and streams

The app uses yt-dlp, FFmpeg and Deno for video pages. Install them from Settings > Media > Helper
programs. DRM-protected video is refused.

### YouTube

Paste a YouTube link (watch, Shorts, live, youtu.be, playlist or channel) and Download Buddy lists the
resolutions the video has, from 144p up to 4K and 8K, each with its approximate size, plus audio-only
M4A and MP3. Pick one and it downloads. The default is H.264 video with stereo AAC sound in MP4, which plays
almost everywhere; 1440p and 4K use VP9, which YouTube offers instead of H.264 at those sizes. The same list
shows in the desktop app, the browser extension (via "Download this page's video") and the Android app.
From a terminal:

```
buddy-cli video <url> --list            # show the resolutions and sizes
buddy-cli video <url> -q 1080 -o <dir>  # 2160, 1440, 1080, 720, 480, 360, 240, 144, best
buddy-cli video <url> -q mp3            # audio only: mp3 or m4a
```

Tests with the real tools are skipped by default. See the top of `crates/buddy-core/tests/tools_real.rs`
and `media_real.rs`. The browser checks are in `apps/extension/e2e` (run `sh scripts/build-release.sh`
and `pnpm build` in `apps/extension` first).

## Torrents and schedules

Paste a magnet link, open a `.torrent` file, or use "Open .torrent file" in the Add dialog. Time rules
for the queue are under Settings > Scheduler. The installer registers the app for `.torrent` files and
magnet links. There is no auto-update yet.

## Android

Build on Windows from Git Bash, with the Android SDK, an NDK, the three Rust Android targets and
`cargo-ndk` installed, and `ANDROID_HOME` and `ANDROID_NDK_HOME` set:

```bash
bash apps/android/rust.sh                  # engine libraries and Kotlin bindings
cd apps/android
./gradlew assembleDebug testDebugUnitTest lintDebug
./gradlew assembleRelease                  # app/build/outputs/apk/release
```

A release APK is signed only when `apps/android/keystore.properties` exists (`storeFile`,
`storePassword`, `keyAlias`, `keyPassword`). The key and that file are not in git. Back them up: an
update can only be installed over an app signed with the same key.

To use a phone browser that supports extensions, run `pnpm build:mobile` in `apps/extension`, load the
build in the browser, and pair it with the code under Settings > Browser pairing in the app.
