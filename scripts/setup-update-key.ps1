# Run this once, before the first release. It makes the key that signs app updates, puts its
# public half into the app, and walks you through saving the private half as a GitHub secret.
#   powershell -ExecutionPolicy Bypass -File scripts\setup-update-key.ps1
# Installed apps only take updates signed with this key: keep the key file and its password
# somewhere safe as well. If they are lost, users have to install the next version by hand.
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot
$key = Join-Path $HOME ".tauri\download-buddy-update.key"
$conf = Join-Path $root "apps\desktop\src-tauri\tauri.conf.json"
$repo = "https://github.com/arghyadebsikder/downloadBuddy"

if (Test-Path $key) {
    Write-Host "Using the key that is already there: $key"
} else {
    New-Item -ItemType Directory -Force (Split-Path $key) | Out-Null
    Set-Location (Join-Path $root "apps\desktop")
    if (-not (Test-Path "node_modules")) { pnpm install }
    Write-Host "Choose a password for the key, or just press Enter for none."
    pnpm tauri signer generate -w $key
    if (-not (Test-Path "$key.pub")) { throw "The key was not made." }
}

# The public half goes into the app. It is not a secret.
$public = (Get-Content "$key.pub" -Raw).Trim()
$text = [IO.File]::ReadAllText($conf)
$changed = [regex]::Replace($text, '"pubkey": "[^"]*"', "`"pubkey`": `"$public`"")
[IO.File]::WriteAllText($conf, $changed)
Write-Host "`nThe public key is now in apps\desktop\src-tauri\tauri.conf.json."

Get-Content $key -Raw | Set-Clipboard
Write-Host "`nThe private key is on your clipboard. On the page that opens now:"
Write-Host "  Name:   TAURI_SIGNING_PRIVATE_KEY"
Write-Host "  Secret: paste it, then press 'Add secret'."
Write-Host "If you chose a password, add a second secret, TAURI_SIGNING_PRIVATE_KEY_PASSWORD."
Start-Process "$repo/settings/secrets/actions/new"
Read-Host "`nPress Enter when the secret is saved (this also clears the clipboard)" | Out-Null
Set-Clipboard " "

Write-Host "`nLast step, save the public key in the project:"
Write-Host "  git add apps/desktop/src-tauri/tauri.conf.json"
Write-Host "  git commit -m `"release: add the public key that updates are signed with`""
Write-Host "  git push"
