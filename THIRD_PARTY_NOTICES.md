# Third-party software

Download Buddy is built with these, each under its own license.

## Packed inside the installers and the Android app

| Software | Use | License | Source |
|---|---|---|---|
| yt-dlp | video sites | Unlicense | https://github.com/yt-dlp/yt-dlp |
| FFmpeg (GPL builds) | joining video and audio; runs as a separate program | GPL v3 | https://ffmpeg.org, builds: https://github.com/FFmpeg-Builds/FFmpeg-Builds, https://ffmpeg.martin-riedl.de |
| Deno | some sites' scripts (desktop) | MIT | https://github.com/denoland/deno |
| youtubedl-android (with Python, QuickJS, FFmpeg) | yt-dlp on Android | GPL v3 | https://github.com/JunkFood02/youtubedl-android |
| JNA | Kotlin to Rust calls (Android) | Apache 2.0 or LGPL 2.1 | https://github.com/java-native-access/jna |

## Font

The apps' text is set in Figtree, packed with them: Copyright 2022 The Figtree Project Authors
(https://github.com/erikdkennedy/figtree), licensed under the SIL Open Font License, Version 1.1
([full text](docs/licenses/Figtree-OFL.txt)).

## Libraries

Rust: Tauri, Tokio, reqwest, rustls, librqbit, axum, rusqlite (SQLite), keyring, UniFFI and others,
mostly MIT and Apache 2.0; see `Cargo.lock`. JavaScript: React, Zustand, TanStack Virtual, Lucide,
WXT and others, mostly MIT and ISC; see the `pnpm-lock.yaml` files. Android: Jetpack Compose and
AndroidX (Apache 2.0).
