//! What the desktop app asks of the operating system: opening torrents, autostart, power.
use buddy_core::schedule::FinishAction;
use buddy_core::torrent::Source;
use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;

/// The magnet link or .torrent file among the command-line arguments, if any.
pub fn torrent_arg(args: &[String]) -> Option<String> {
    args.iter()
        .skip(1)
        .find(|a| a.starts_with("magnet:") || a.to_lowercase().ends_with(".torrent"))
        .cloned()
}

/// A magnet link, a .torrent file on disk, or a web link to one (fetched with `headers`).
pub async fn torrent_source(s: &str, headers: &[(String, String)]) -> Result<Source, String> {
    let s = s.trim();
    let mut out = Source {
        magnet: None,
        bytes: None,
        peers: vec![],
    };
    if s.starts_with("magnet:") {
        out.magnet = Some(s.into());
    } else if s.starts_with("http://") || s.starts_with("https://") {
        let r = reqwest::Client::new()
            .get(s)
            .headers(buddy_core::http::header_map(headers))
            .send()
            .await
            .and_then(|r| r.error_for_status());
        let r = r.map_err(|e| format!("Couldn't get the .torrent file: {e}"))?;
        if r.content_length().is_some_and(|n| n > MAX_TORRENT) {
            return Err("That file is too big to be a .torrent file.".into());
        }
        out.bytes = Some(r.bytes().await.map_err(|e| e.to_string())?.to_vec());
    } else {
        let meta =
            std::fs::metadata(s).map_err(|e| format!("Couldn't read the .torrent file: {e}"))?;
        if meta.len() > MAX_TORRENT {
            return Err("That file is too big to be a .torrent file.".into());
        }
        out.bytes = Some(std::fs::read(s).map_err(|e| e.to_string())?);
    }
    Ok(out)
}

const MAX_TORRENT: u64 = 20 * 1024 * 1024;

pub fn set_autostart(app: &AppHandle, on: bool) {
    let a = app.autolaunch();
    if a.is_enabled().unwrap_or(false) != on {
        let r = if on { a.enable() } else { a.disable() };
        if let Err(e) = r {
            eprintln!("couldn't change autostart: {e}");
        }
    }
}

/// Sleeps or shuts down the computer (after the on-screen countdown).
pub fn power(action: FinishAction) {
    let cmd: &[&str] = match action {
        FinishAction::Sleep if cfg!(windows) => {
            &["rundll32.exe", "powrprof.dll,SetSuspendState", "0,1,0"]
        }
        FinishAction::Shutdown if cfg!(windows) => &["shutdown", "/s", "/t", "0"],
        FinishAction::Sleep if cfg!(target_os = "macos") => &["pmset", "sleepnow"],
        FinishAction::Shutdown if cfg!(target_os = "macos") => {
            &["osascript", "-e", "tell app \"System Events\" to shut down"]
        }
        FinishAction::Sleep => &["systemctl", "suspend"],
        FinishAction::Shutdown => &["systemctl", "poweroff"],
        FinishAction::Nothing | FinishAction::Quit => return,
    };
    if let Err(e) = std::process::Command::new(cmd[0]).args(&cmd[1..]).spawn() {
        eprintln!("couldn't run {}: {e}", cmd[0]);
    }
}

/// The installer renames programs that were running during an update to `*.exe.old<n>`. Delete
/// those once nothing runs from them any more (whatever is still running just stays).
pub fn sweep_replaced_programs() {
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    else {
        return;
    };
    for d in [dir.clone(), dir.join("tools")] {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if name.contains(".exe.old") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}
