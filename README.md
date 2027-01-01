# Download Buddy

A free, open-source download manager: many connections per file, pause and resume, video sites,
streams and torrents, with a desktop app, an Android app and browser extensions. No ads, no
account, no tracking.

- Splits each file into parts and downloads them at once; picks up where it stopped after a crash,
  a reboot or a lost network.
- Video and audio from the sites [yt-dlp](https://github.com/yt-dlp/yt-dlp) supports, including
  YouTube in every resolution the video has, and HLS / DASH streams.
- Torrents and magnet links, a queue, schedules, speed limits, proxy support.
- Takes over downloads from your browser, with the sign-in the browser has.
- Downloads are sorted into `Video`, `Music`, `Documents`, `Compressed`, `Programs`, `Images` and
  `Other`.

Copy-protected (DRM) video, such as Netflix or Spotify, is refused. Download only what you have the
right to download: some sites' terms forbid it, and copyright law applies.

## Where it runs

| System | State |
|---|---|
| Windows 10 and 11 (x64) | Tried on a real PC |
| Windows on ARM | Built automatically, not yet tried on a device |
| macOS (Apple chip and Intel) | Built and unit-tested automatically, not yet tried on a Mac |
| Linux (x64 and ARM64) | Built and unit-tested automatically, not yet tried on a desktop |
| Android 8 or newer | Built automatically; an earlier build was tried on an emulator, none on a phone |
| Chrome, Edge | Extension available |
| Brave, Vivaldi, Opera, Chromium | Same extension, not yet tried |
| Firefox 128 or newer | Extension available |
| LibreWolf | Same as Firefox, not yet tried |
| Safari, iPhone, iPad | Not supported |

Reports from real Macs, Linux desktops and phones are very welcome.

## Install

Download from the [Releases page](https://github.com/arghyadebsikder/downloadBuddy/releases).
`<version>` below is the number of the release. `SHA256SUMS.txt` on the same page lets you check a
file: `Get-FileHash <file>` in PowerShell, `shasum -a 256 <file>` on a Mac, `sha256sum <file>` on
Linux.

The programs are not signed with a paid certificate, so Windows, macOS and Android warn you the
first time. The steps below say what you will see.

### Windows

1. Download `Download.Buddy_<version>_x64-setup.exe` (`arm64` for Windows on ARM).
2. If an older Download Buddy is running, right-click its icon near the clock and choose **Quit**.
3. Run the file. On "Windows protected your PC", click **More info**, then **Run anyway**. Your
   browser or antivirus may also ask you to confirm that you want to keep the file.
4. Open **Download Buddy** from the Start menu.

### macOS

1. Apple menu > **About This Mac**: "Apple M..." needs the `aarch64.dmg`, Intel the `x64.dmg`.
2. Open the `.dmg` and drag **Download Buddy** into **Applications**.
3. Open it. macOS blocks it the first time ("Apple could not verify...").
4. Go to **System Settings > Privacy & Security**, scroll down, click **Open Anyway** and confirm.
5. If macOS says the app is "damaged", run this in **Terminal**, then open the app again:
   `xattr -cr "/Applications/Download Buddy.app"`

### Linux

Run these in the folder that holds the file. The packages need Ubuntu 22.04, Debian 12 or an
equally new system.

```bash
sudo apt install ./Download.Buddy_<version>_amd64.deb          # Ubuntu, Debian, Mint
sudo dnf install ./Download.Buddy-<version>-1.x86_64.rpm       # Fedora (openSUSE: zypper)
chmod +x Download.Buddy_<version>_amd64.AppImage               # anything else
./Download.Buddy_<version>_amd64.AppImage
```

If the AppImage does not start, install FUSE 2 (`libfuse2`, or `libfuse2t64` on Ubuntu 24.04 and
newer). On ARM computers take the `arm64` / `aarch64` files.

### Android

1. Download `Download-Buddy-<version>-android.apk` on the phone and tap it.
2. If asked, tap **Settings**, turn on **Allow from this source**, go back and tap **Install**.
3. If Play Protect warns you, tap **More details**, then **Install anyway**.
4. Open the app and allow notifications.

In some countries (Brazil, Indonesia, Singapore and Thailand now, everywhere from 2027) Google
limits apps from developers it has not verified. If your phone refuses to install the app, see
[Android's advice on unverified developers](https://developer.android.com/developer-verification).

If a YouTube download fails (for example with error 403), open **Settings** in the app and tap
**Update yt-dlp now**.

### Browser extension: Chrome, Edge, Brave, Vivaldi, Opera

Install and open the desktop app first.

1. Unzip `download-buddy-extension-<version>-chrome.zip` into a folder you will keep. If you delete
   the folder, the extension stops working.
2. Open `chrome://extensions` (Edge: `edge://extensions`, and so on).
3. Turn on **Developer mode**, click **Load unpacked** and choose the folder with `manifest.json`.
4. In the desktop app, **Settings > Browser** should show your browser as connected. If not, click
   **Repair integration** and restart the browser.

### Browser extension: Firefox

- If the release has a `.xpi` file, open it in Firefox and click **Add**. That is all.
- With only the `-firefox.zip`: open `about:debugging#/runtime/this-firefox`, click **Load
  Temporary Add-on** and choose the zip. Firefox forgets it when it closes.

Browsers installed as Flatpak or Snap packages on Linux may not be able to reach the app.

### Phone browsers that support extensions

Load `download-buddy-extension-<version>-mobile.zip` in the browser, then pair it with the code
under **Settings > Browser pairing** in the Android app.

### Updates

The desktop app and the Android app look for a new version on the Releases page once a day and
offer it. Nothing is installed until you press the button. You can also check, or turn this off,
in **Settings**.

- **Desktop:** press **Update and restart**. Unfinished downloads continue afterwards. A `.deb` or
  `.rpm` install asks for your password.
- **Android:** press **Update**, and when Android asks, allow Download Buddy to install apps.
- **Browser extensions** installed by hand do not update themselves: load the new zip from the
  release. An extension installed from a browser's add-on store is updated by the browser.

## Use

- **A link:** paste it into the box at the top and press **Download** (on Android, **Paste a
  link**). Several links at once work too.
- **A video:** paste the page's address, then pick a resolution or **Sound only** (M4A or MP3). In
  the browser, use the **Download** button on the video or in the extension's popup.
- **Torrents:** paste a magnet link, or open a `.torrent` file with Download Buddy. On a computer
  you can also press **Download** with the box empty and choose **Open .torrent file**.
- **Speed limit:** at the bottom of the sidebar on a computer (right-click a download to limit just
  that one), in **Settings** on Android.
- **Schedules:** in **Settings**, and on a computer so is the proxy.

Before a download a window shows the name, size and folder, or a video's qualities (the popup's
video card, where you have already picked one, starts at once). Turn it off in Settings (or tick
"don't ask again") to start the browser's downloads at once. The app keeps running in the tray when its window is
closed and starts with your computer; both can be turned off.

From a terminal (`buddy-cli`, built from source):

```
buddy-cli get <url> -c 8 -o <dir>
buddy-cli video <url> --list
buddy-cli video <url> -q 1080 -o <dir>     # 2160 ... 144, best, mp3, m4a
```

## Build from source

You need [Rust](https://rustup.rs) (stable), Node.js 22 and pnpm; on Windows also the Microsoft C++
Build Tools and WebView2; on Linux the packages listed in
[`.github/workflows/ci.yml`](.github/workflows/ci.yml).

```bash
cargo test --workspace
cd apps/desktop && pnpm install && pnpm test
pnpm tauri dev          # run the app
pnpm bundle             # installers, with the helper programs packed in
cd ../extension && pnpm install && pnpm build && pnpm build:firefox
```

On Windows, `powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1` tests and builds
everything into `release\`. Android: see [docs/ANDROID.md](docs/ANDROID.md).

| Folder | What is in it |
|---|---|
| `crates/buddy-core` | the download engine |
| `crates/buddy-cli` | command-line tool |
| `crates/buddy-host` | what the browser talks to |
| `crates/buddy-ffi` | the engine for Android |
| `crates/test-server` | a local server that misbehaves on demand, for tests |
| `apps/desktop` | Tauri + React desktop app |
| `apps/extension` | browser extension (WXT) |
| `apps/android` | Kotlin app |

## More

[Privacy](PRIVACY.md) · [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md) ·
[Changes](CHANGELOG.md) · [Third-party software](THIRD_PARTY_NOTICES.md)

## License

[GPL-3.0](LICENSE). You may use, study, change and share Download Buddy. If you distribute it or a
changed version, you must give its source code under the same license. It comes with no warranty.
Software packed with it keeps its own license ([Third-party software](THIRD_PARTY_NOTICES.md)).
