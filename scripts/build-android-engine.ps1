# Builds the Rust engine for the Android app (libraries, Kotlin bindings and yt-dlp), after which
# Android Studio can build the app. Run it again when anything under crates\ changes.
#   powershell -ExecutionPolicy Bypass -File scripts\build-android-engine.ps1
# Needs: Rust, cargo-ndk, the three Android targets, Node.js, Git and an Android NDK (docs\ANDROID.md).
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

foreach ($tool in "cargo", "cargo-ndk", "node", "git") {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
        throw "$tool was not found. See docs\ANDROID.md for how to install it."
    }
}
# In PowerShell, "bash" is usually the Linux subsystem's. The script needs the one from Git.
$bash = Join-Path (Split-Path (Split-Path (Get-Command git).Source)) "bin\bash.exe"
# git can also come first on the PATH from a subfolder of Git (mingw64\bin): then look where Git installs.
if (-not (Test-Path $bash)) { $bash = Join-Path $env:ProgramFiles "Git\bin\bash.exe" }
if (-not (Test-Path $bash)) { throw "Git Bash was not found at $bash" }
if (-not $env:ANDROID_HOME) { $env:ANDROID_HOME = Join-Path $env:LOCALAPPDATA "Android\Sdk" }

# Tools write progress to stderr, which is not a failure: only the exit code counts.
$ErrorActionPreference = "Continue"
& $bash apps/android/rust.sh
if ($LASTEXITCODE -ne 0) { throw "Building the engine failed (exit code $LASTEXITCODE)" }
Write-Host "`nThe engine is ready. Open apps\android in Android Studio and build." -ForegroundColor Green
