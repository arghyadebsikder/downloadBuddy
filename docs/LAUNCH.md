# Launch checklist

Everything here is free.

## Before the first release

- [ ] Choose the license and add the `LICENSE` file. GPL-3.0 fits: the Android app uses a GPL-3.0
      library.
- [ ] GitHub > Settings > Code security: turn on **Private vulnerability reporting**.
- [ ] Merge the release branch into `main`.
- [ ] Optional, for a Firefox extension that stays installed: create a key at
      https://addons.mozilla.org/developers/addon/api/key/ and save it under repository
      **Settings > Secrets and variables > Actions** as `AMO_API_KEY` and `AMO_API_SECRET`.

## Release

1. `git tag v1.0.0` then `git push origin v1.0.0`. GitHub builds everything and makes a **draft**
   release (about half an hour).
2. Build the signed APK ([ANDROID.md](ANDROID.md)) and attach it to the draft.
3. Try the installers on the computers you can reach, then press **Publish release**.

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
