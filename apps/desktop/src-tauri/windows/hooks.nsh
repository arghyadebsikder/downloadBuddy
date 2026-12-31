; Installer steps added to Tauri's.
;
; Windows can't overwrite a program that is running, and the browser helper (buddy-host.exe) is
; started again by Chrome, Edge or Firefox within a couple of seconds after it is stopped (the
; extension reconnects). Stopping it once is therefore a race the installer loses. What always
; works is to rename the running programs out of the way: Windows allows renaming a program that
; is running, and the new file is then written under the free name. The renamed ones are deleted
; afterwards, or by the app the next time it starts.

; Progress is written here, so a future failure can be read instead of guessed.
!macro DownloadBuddyLog text
  FileOpen $R9 "$TEMP\download-buddy-install.log" a
  FileSeek $R9 0 END
  FileWrite $R9 "${text}$\r$\n"
  FileClose $R9
!macroend

; Moves every *.exe in the folder in $R0 to *.exe.old<n>.
!macro DownloadBuddyFunctions un
  Function ${un}DownloadBuddyAside
    Push $R1
    Push $R2
    Push $R3
    FindFirst $R1 $R2 "$R0\*.exe"
    .next:
      StrCmp $R2 "" .done
      ; The uninstaller may be the program doing this: leave it alone.
      StrCmp $R2 "uninstall.exe" .skip
      StrCpy $R3 0
      .try:
        IfFileExists "$R0\$R2.old$R3" 0 .free
        ; A leftover from an earlier update: remove it if nothing runs from it any more.
        Delete "$R0\$R2.old$R3"
        IfFileExists "$R0\$R2.old$R3" 0 .free
        IntOp $R3 $R3 + 1
        IntCmp $R3 30 .skip .try .skip
      .free:
        ClearErrors
        Rename "$R0\$R2" "$R0\$R2.old$R3"
        IfErrors 0 .moved
        !insertmacro DownloadBuddyLog "could not move $R0\$R2 aside"
        Goto .skip
      .moved:
        !insertmacro DownloadBuddyLog "moved $R0\$R2 aside as .old$R3"
      .skip:
      FindNext $R1 $R2
      Goto .next
    .done:
    FindClose $R1
    Pop $R3
    Pop $R2
    Pop $R1
  FunctionEnd
!macroend
!insertmacro DownloadBuddyFunctions ""
!insertmacro DownloadBuddyFunctions "un."

; Stops everything that runs from the install folder: the app, the browser helper, and yt-dlp,
; FFmpeg or Deno if a download is using them. Repeats until nothing is left (for up to 5 s),
; because the browser may start the helper again in between.
!macro DownloadBuddyStopAll
  nsExec::Exec `powershell -NoProfile -ExecutionPolicy Bypass -Command "$$p='$INSTDIR\'; for ($$i=0; $$i -lt 10; $$i++) { $$l=@(Get-CimInstance Win32_Process | Where-Object { $$_.ExecutablePath -and $$_.ExecutablePath.StartsWith($$p, 'OrdinalIgnoreCase') -and $$_.ProcessId -ne $$PID -and $$_.Name -ne 'uninstall.exe' }); if (-not $$l) { break }; $$l | ForEach-Object { Stop-Process -Id $$_.ProcessId -Force -ErrorAction SilentlyContinue }; Start-Sleep -Milliseconds 500 }"`
  Pop $0
  !insertmacro DownloadBuddyLog "stopped programs in $INSTDIR (powershell exit code $0)"
!macroend

!macro DownloadBuddyMoveAll un
  StrCpy $R0 "$INSTDIR"
  Call ${un}DownloadBuddyAside
  StrCpy $R0 "$INSTDIR\tools"
  Call ${un}DownloadBuddyAside
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro DownloadBuddyLog "--- install into $INSTDIR"
  !insertmacro DownloadBuddyStopAll
  !insertmacro DownloadBuddyMoveAll ""
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Whatever could not be deleted is still running; the app removes it when it next starts.
  Delete "$INSTDIR\*.exe.old*"
  Delete "$INSTDIR\tools\*.exe.old*"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro DownloadBuddyLog "--- uninstall from $INSTDIR"
  !insertmacro DownloadBuddyStopAll
  !insertmacro DownloadBuddyMoveAll "un."
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; The entries that told browsers where the helper is.
  DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\com.downloadbuddy.host"
  DeleteRegKey HKCU "Software\Microsoft\Edge\NativeMessagingHosts\com.downloadbuddy.host"
  DeleteRegKey HKCU "Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\com.downloadbuddy.host"
  DeleteRegKey HKCU "Software\Chromium\NativeMessagingHosts\com.downloadbuddy.host"
  DeleteRegKey HKCU "Software\Mozilla\NativeMessagingHosts\com.downloadbuddy.host"
  Delete /REBOOTOK "$INSTDIR\*.exe.old*"
  Delete /REBOOTOK "$INSTDIR\tools\*.exe.old*"
  RMDir "$INSTDIR\tools"
  RMDir "$INSTDIR"
!macroend
