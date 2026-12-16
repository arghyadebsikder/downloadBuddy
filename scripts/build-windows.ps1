# Tests and builds everything that can be built on Windows into .\release: the installer, the
# browser extensions, the command-line tool and the Android APK.
# Run from the project folder in PowerShell:   powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
# Add -SkipAndroid to leave the APK out. macOS and Linux installers are built on GitHub
# (.github\workflows\release.yml).
param([switch]$SkipAndroid)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
$root = (Get-Location).Path

function Run($what, [scriptblock]$cmd) {
    Write-Host "`n=== $what ===" -ForegroundColor Cyan
    # Tools write progress to stderr, which is not a failure: only the exit code counts.
    $ErrorActionPreference = "Continue"
    & $cmd
    if ($LASTEXITCODE -ne 0) { throw "$what failed (exit code $LASTEXITCODE)" }
}

# Windows can't replace a program while it runs. Closing the window only hides it in the tray.
$built = Join-Path $root "target\release\download-buddy.exe"
if (Test-Path $built) {
    try { [IO.File]::Open($built, "Open", "ReadWrite", "None").Dispose() }
    catch {
        throw "Download Buddy is running from this folder, so it can't be rebuilt. Right-click its icon near the clock, choose Quit, then run this again."
    }
}

$version = (Get-Content apps\desktop\src-tauri\tauri.conf.json -Raw | ConvertFrom-Json).version
New-Item -ItemType Directory -Force release | Out-Null

Run "Engine tests"        { cargo test --workspace }
Push-Location apps\desktop
Run "Desktop packages"    { pnpm install }
Run "Desktop type check"  { pnpm lint }
Run "Desktop UI tests"    { pnpm test }
# `bundle` puts the browser helper (buddy-host) inside the installer; plain `tauri build` doesn't.
Run "Desktop installer"   { pnpm bundle --bundles nsis }
Pop-Location
Run "Command-line tool"   { cargo build --release -p buddy-cli }

Push-Location apps\extension
Run "Extension packages"      { pnpm install }
Run "Extension tests"         { pnpm test }
Run "Chrome and Edge package" { pnpm exec wxt zip }
Run "Firefox package"         { pnpm exec wxt zip -b firefox --mv3 }
Pop-Location

Copy-Item "target\release\bundle\nsis\Download Buddy_${version}_x64-setup.exe" release -Force
Copy-Item target\release\buddy-cli.exe release -Force
Copy-Item "apps\extension\.output\*-$version-chrome.zip", "apps\extension\.output\*-$version-firefox.zip" release -Force

if (-not $SkipAndroid) {
    # In PowerShell, "bash" is usually the Linux subsystem's. The script needs the one from Git.
    $bash = Join-Path (Split-Path (Split-Path (Get-Command git).Source)) "bin\bash.exe"
    if (-not (Test-Path $bash)) { throw "Git Bash was not found at $bash" }
    if (-not $env:ANDROID_HOME) { $env:ANDROID_HOME = Join-Path $env:LOCALAPPDATA "Android\Sdk" }
    # Java can't open its local sockets when the temp folder's path has spaces.
    if ($env:USERPROFILE.Contains(" ") -and -not $env:JAVA_TOOL_OPTIONS) {
        $env:JAVA_TOOL_OPTIONS = "-Djdk.net.unixdomain.tmpdir=C:/Users/Public"
    }

    Run "Android engine libraries" { & $bash apps/android/rust.sh }
    Push-Location apps\android
    Run "Android unit tests"       { .\gradlew.bat testDebugUnitTest }
    Run "Android release APK"      { .\gradlew.bat assembleRelease }
    Pop-Location
    Copy-Item apps\android\app\build\outputs\apk\release\app-release.apk "release\Download-Buddy-$version-android.apk" -Force
}

Write-Host "`nDone. Version $version is ready to install:" -ForegroundColor Green
Get-ChildItem release | Where-Object { $_.Name -like "*$version*" -or $_.Name -eq "buddy-cli.exe" } |
    Format-Table Name, @{n="MB"; e={[math]::Round($_.Length / 1MB, 1)}}
