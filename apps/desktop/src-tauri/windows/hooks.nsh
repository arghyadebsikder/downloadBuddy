; Installer steps added to Tauri's. Windows can't replace a program that is running, so stop
; everything that runs from the install folder first: the app, the browser helper that Chrome
; and Firefox keep open (buddy-host.exe), and yt-dlp, FFmpeg or Deno if a download is using them.
!macro DownloadBuddyStopAll
  nsExec::Exec `powershell -NoProfile -ExecutionPolicy Bypass -Command "Get-CimInstance Win32_Process | Where-Object { $$_.ExecutablePath -and $$_.ExecutablePath.StartsWith('$INSTDIR\', 'OrdinalIgnoreCase') } | ForEach-Object { Stop-Process -Id $$_.ProcessId -Force -ErrorAction SilentlyContinue }"`
  Pop $0
  ; Let Windows release the files.
  Sleep 1500
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro DownloadBuddyStopAll
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro DownloadBuddyStopAll
!macroend
