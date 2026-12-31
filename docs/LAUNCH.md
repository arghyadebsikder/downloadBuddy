# Launch checklist

Everything here is free.

## Before the first release

- [x] License: GPL-3.0, in the `LICENSE` file.
- [ ] GitHub > Settings > Code security: turn on **Private vulnerability reporting**.
- [ ] Make the key that signs updates. On your PC, in the project folder, run
      `powershell -ExecutionPolicy Bypass -File scripts\setup-update-key.ps1`, follow what it says,
      and commit the change it makes. **Do this before the first release:** an app that went out
      without the key can never update itself, so a tagged build fails until it is there.
- [ ] Keep a copy of the key file (`.tauri\download-buddy-update.key` in your user folder), its
      password, and the Android keystore somewhere safe, away from this computer.
- [ ] Merge the release branch into `main`.
- [ ] Optional, for a Firefox extension that stays installed: create a key at
      https://addons.mozilla.org/developers/addon/api/key/ and save it under repository
      **Settings > Secrets and variables > Actions** as `AMO_API_KEY` and `AMO_API_SECRET`.

## Release

1. `git tag v1.0.0` then `git push origin v1.0.0`. GitHub builds everything and makes a **draft**
   release (about half an hour).
2. Build the signed APK ([ANDROID.md](ANDROID.md)) and attach it to the draft. Android phones are
   only offered a release that has an `.apk`.
3. Try the installers on the computers you can reach, then press **Publish release**. Installed
   apps are offered the new version within a day. Do not tick "pre-release": they skip those.

## Every later release

Raise the version number in `apps/desktop/src-tauri/tauri.conf.json`, in the `Cargo.toml` of the app
and of each crate, in both `package.json` files, and `versionName` **and** `versionCode` in
`apps/android/app/build.gradle.kts`. Then follow **Release** above with the new tag. If a release
turns out bad, publish a fixed one with a higher number: apps never go back to an older version.

## Free places to list it, after the release

| Place | Note |
|---|---|
| [Microsoft Edge Add-ons](https://learn.microsoft.com/en-us/microsoft-edge/extensions/publish/create-dev-account) | No registration fee. Its policy 2.8 bans enabling unauthorized downloading of copyrighted media, so the video button may be rejected. |
| [Firefox Add-ons](https://addons.mozilla.org/developers/) | Public listing, reviewed by Mozilla. |
| [winget](https://github.com/microsoft/winget-pkgs) | `winget install` for Windows users. |
| [SignPath Foundation](https://signpath.org) | Free Windows code signing for open source, which quiets the warning. Needs a published, maintained project with some reputation. |

Not free: the Chrome Web Store (one-time fee), Google Play (fee; it also bans YouTube downloaders),
Apple's developer program (yearly fee, needed to remove the macOS warning).

## Android in 2027

Google plans to require developer verification for apps on certified phones everywhere in 2027
(already in Brazil, Indonesia, Singapore and Thailand). The free "limited" account covers only 50
devices; a full account costs 25 US dollars once. Without it, users must turn on Android's advanced
install option. See https://developer.android.com/developer-verification.
