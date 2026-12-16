//! Running helper programs (yt-dlp, ffmpeg) without a console window, and stopping them with
//! everything they started.
use std::path::Path;
use std::process::Stdio;
use tokio::process::Command;

pub fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    #[cfg(unix)]
    c.process_group(0); // so `kill_tree` reaches grandchildren too
    c
}

/// Ends a process and its children (yt-dlp starts ffmpeg).
pub async fn kill_tree(pid: Option<u32>) {
    let Some(pid) = pid else { return };
    #[cfg(windows)]
    {
        let _ = command(Path::new("taskkill"))
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    #[cfg(not(windows))]
    {
        // The whole group: yt-dlp's standalone builds start Python, which starts FFmpeg.
        let _ = command(Path::new("kill"))
            .args(["-KILL", "--", &format!("-{pid}")])
            .status()
            .await;
    }
}
