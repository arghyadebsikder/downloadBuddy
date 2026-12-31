# Building the Android app

The engine is written in Rust and built by a script; Android Studio builds the rest.

## Once

1. Install [Android Studio](https://developer.android.com/studio), [Rust](https://rustup.rs),
   [Node.js](https://nodejs.org) 22 or newer and [Git](https://git-scm.com).
2. In Android Studio, **Settings > Languages & Frameworks > Android SDK**: under **SDK Tools** tick
   **NDK (Side by side)** (version 28 or newer), under **SDK Platforms** tick **Android 15 (API 35)**.
3. In a terminal:

```
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk
```

## Each release

1. Build the engine, from the project folder.

   Windows (PowerShell):

```
powershell -ExecutionPolicy Bypass -File scripts\build-android-engine.ps1
```

   macOS and Linux: `bash apps/android/rust.sh`

2. In Android Studio choose **Open** and pick the `apps/android` folder. Let it sync.
3. **Build > Generate Signed App Bundle or APK > APK**. Choose your keystore
   (`apps/android/downloadbuddy-release.jks` on the computer that made it), pick **release**.
4. Rename the APK to `Download-Buddy-<version>-android.apk` and attach it to the release.

Without the wizard: `gradlew assembleRelease` signs the APK when `apps/android/keystore.properties`
(`storeFile`, `storePassword`, `keyAlias`, `keyPassword`) exists.

**Keep the keystore and its passwords safe, in two places.** An update installs over the old app
only when it is signed with the same key. The key is never committed to git.

For a new version raise `versionCode` and `versionName` in `apps/android/app/build.gradle.kts`.

## If the build fails

- **"Unable to establish loopback connection"** (Windows, usually when the user name has a space):
  add a user environment variable `JAVA_TOOL_OPTIONS` with the value
  `-Djdk.net.unixdomain.tmpdir=C:/Users/Public`, then restart Android Studio.
- **"The download engine isn't built yet"**: run step 1.
