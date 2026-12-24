# Download Buddy

A fast, reliable download manager (IDM-style) built on one Rust engine.

- `crates/buddy-core` the engine (multi-connection downloads, work stealing, resume)
- `crates/buddy-cli` command-line front end: `buddy-cli get <url> -c 8 -o <dir>`
- `crates/test-server` local server that serves test files and misbehaves on demand
- `apps/desktop` Tauri 2 + React desktop app
- `apps/extension` Chrome and Firefox extension, plus a build for phone browsers
- `apps/android` Kotlin app that runs the engine through `crates/buddy-ffi`

## Install Download Buddy 0.5.1 (step by step)

### 1. Get the right file

| Your device | File to install | Where it is |
|---|---|---|
| Windows 10 or 11 (64-bit) | `Download Buddy_0.5.1_x64-setup.exe` | GitHub artifact `download-buddy-windows`, or `release\` if you built it |
| Mac with Apple chip (M1 or newer) | `Download Buddy_0.5.1_aarch64.dmg` | GitHub artifact `download-buddy-macos-apple-silicon` |
| Mac with Intel chip | `Download Buddy_0.5.1_x64.dmg` | GitHub artifact `download-buddy-macos-intel` |
| Ubuntu, Debian, Mint | `Download Buddy_0.5.1_amd64.deb` | GitHub artifact `download-buddy-linux` |
| Fedora, openSUSE | `Download Buddy-0.5.1-1.x86_64.rpm` | GitHub artifact `download-buddy-linux` |
| Other 64-bit Linux | `Download Buddy_0.5.1_amd64.AppImage` | GitHub artifact `download-buddy-linux` |
| Android 8 or newer | `Download-Buddy-0.5.1-android.apk` | `release\` on the Windows PC that built it |
| Chrome, Edge, Brave | `download-buddy-extension-0.5.1-chrome.zip` | `release\` on the Windows PC that built it |
| Firefox (computer) | `download-buddy-extension-0.5.1-firefox.zip` | `release\` on the Windows PC that built it |

**How to download a GitHub artifact**

1. Sign in to GitHub (artifacts can't be downloaded without an account).
2. Open <https://github.com/arghyadebsikder/downloadBuddy/actions/workflows/release.yml>.
3. Click the newest run with a green tick.
4. Scroll to **Artifacts** at the bottom and click the one for your computer. You get a `.zip`.
5. Unzip it. The installer is inside (sometimes in a folder such as `dmg` or `deb`).

GitHub deletes artifacts after 90 days. To make new ones, press **Run workflow** on that page.

**Where `release\` is:** inside the project folder on the PC, for example
`Documents\Project\downloadBuddy\release`. To create it, see [Release builds](#release-builds).

### 2. Windows

1. If an older Download Buddy is running, right-click its icon near the clock and choose **Quit**.
2. Double-click `Download Buddy_0.5.1_x64-setup.exe`.
3. If you see "Windows protected your PC", click **More info**, then **Run anyway**. It appears
   because the app has no paid publisher certificate.
4. Follow the installer, then open **Download Buddy** from the Start menu.

That is all. YouTube and other video sites work right away.

### 3. macOS

1. Check your chip: Apple menu > **About This Mac**. "Apple M..." means Apple chip, otherwise Intel.
2. Double-click the `.dmg` for your chip and drag **Download Buddy** into **Applications**.
3. Open it. macOS will block it the first time, because there is no Apple developer signature.
4. Go to **System Settings > Privacy & Security**, scroll down, click **Open Anyway**, and confirm.
5. If macOS says the app is "damaged", open **Terminal**, run this, then open the app again:
   `xattr -cr "/Applications/Download Buddy.app"`

That is all. YouTube and other video sites work right away.

### 4. Linux

Open a terminal in the folder that holds the file, then run the lines for your system.

**Ubuntu, Debian, Mint**

```bash
sudo apt install "./Download Buddy_0.5.1_amd64.deb"
```

**Fedora** (on openSUSE use `zypper` instead of `dnf`)

```bash
sudo dnf install "./Download Buddy-0.5.1-1.x86_64.rpm"
```

**AppImage** (no installing)

```bash
chmod +x "Download Buddy_0.5.1_amd64.AppImage"
./"Download Buddy_0.5.1_amd64.AppImage"
```

If the AppImage does not start, install FUSE 2 (`sudo apt install libfuse2`, or `libfuse2t64` on
Ubuntu 24.04 and newer).

The installers need Ubuntu 22.04, Debian 12 or an equally new system.

### 5. Android

1. Copy `Download-Buddy-0.5.1-android.apk` to the phone (USB cable, Google Drive, or similar).
2. On the phone, tap the file in the **Files** app.
3. If asked, tap **Settings**, turn on **Allow from this source**, go back and tap **Install**.
4. If Play Protect warns you, tap **More details**, then **Install anyway**.
5. Open the app and allow notifications.

That is all. If a YouTube download ever fails (for example with error 403), open **Settings**
(gear icon), tap **Update yt-dlp now**, and add the link again.

Every installer already carries yt-dlp, FFmpeg and the other helpers. Nothing else to install.

### 6. Browser extension: Chrome, Edge, Brave

Install and open the desktop app first.

1. Unzip `download-buddy-extension-0.5.1-chrome.zip` into a folder you will keep, for example
   `Documents\DownloadBuddyExtension`. If you delete the folder, the extension stops working.
2. In the address bar type `chrome://extensions` (Edge: `edge://extensions`, Brave:
   `brave://extensions`).
3. Turn on **Developer mode**.
4. Click **Load unpacked** and choose the folder (the one that contains `manifest.json`).
5. In the desktop app, **Settings > Browser** should show your browser as connected. If not, click
   **Repair integration** and restart the browser.

Flatpak and Snap versions of browsers on Linux can't connect to the app.

### 7. Browser extension: Firefox

The extension is not signed by Mozilla, so normal Firefox only loads it until you close Firefox.

1. Type `about:debugging#/runtime/this-firefox` in the address bar.
2. Click **Load Temporary Add-on** and choose `download-buddy-extension-0.5.1-firefox.zip`.
3. Repeat this after every restart of Firefox.

To keep it installed, use Firefox Developer Edition: set `xpinstall.signatures.required` to `false`
in `about:config`, then open `about:addons`, click the gear, **Install Add-on From File**, and choose
the same zip.

### 8. Your first YouTube download

1. Copy the video's link.
2. In Download Buddy click **Add** and paste it.
3. Choose a resolution, or **Audio only** (M4A or MP3).
4. Click **Download**.

# For developers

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

## Where files go

Downloads are saved in your Downloads folder, sorted like IDM into `Video`, `Music`, `Documents`,
`Compressed`, `Programs`, `Images` and `Other`. A folder is made the first time a type is needed and
reused after that. Picking another folder in the Add dialog saves there as it is, and
Settings > Sort downloads into folders by type turns the sorting off.

The app keeps running in the tray when its window is closed, starts with Windows (hidden), and shows
a progress bar for every download, in the taskbar button too.

## Browser extension downloads

When the browser starts a download, the extension hides Chrome's own download bubble and opens an
IDM-style window: link, file name, the folder it will be saved in, size, and **Start Download /
Download Later / Cancel**. "Let the browser download it" keeps the normal browser download. Tick
"Start downloads at once from now on" (or turn the window off in the extension options) for fully
automatic downloads.

Videos work the same way. The **Download** button on a video (or in the extension popup) opens a
window with the quality list. The recommended resolution (options, 1080p by default, or "Best
available") is preselected, and if the video doesn't have it the closest one is used. Turn on
"Download videos automatically" to skip the window. On feeds such as the Facebook home page the
extension finds the link of the post the video belongs to, because yt-dlp can't read the feed itself.
Hiding Chrome's bubble needs the `downloads.ui` permission and works in Chrome and Edge only.

## Video sites and streams

The app uses yt-dlp, FFmpeg and Deno for video pages. The installers include them, and yt-dlp is
kept up to date automatically. DRM-protected video
is refused.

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
