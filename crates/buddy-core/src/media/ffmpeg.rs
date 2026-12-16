//! ffmpeg jobs: join tracks and change containers without re-encoding.
use super::proc::command;
use crate::error::{BuddyError, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Puts one or two inputs (video, then audio) into `out` as `format` (an ffmpeg muxer name).
/// `codec` is usually `-c copy`.
pub async fn mux(
    ffmpeg: &Path,
    env: &[(String, String)],
    inputs: &[PathBuf],
    out: &Path,
    format: &str,
    codec: &[&str],
) -> Result<()> {
    let mut c = command(ffmpeg);
    c.envs(env.iter().map(|(k, v)| (k, v)));
    c.args(["-y", "-hide_banner", "-loglevel", "error"]);
    for i in inputs {
        c.arg("-i").arg(i);
    }
    if inputs.len() == 2 {
        c.args(["-map", "0:v:0", "-map", "1:a:0"]);
    }
    c.args(codec).args(["-f", format]).arg(out);
    let o = c
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| BuddyError::Io(format!("couldn't start ffmpeg: {e}")))?;
    if o.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&o.stderr);
        let tail: String = err.lines().rev().take(3).collect::<Vec<_>>().join(" | ");
        Err(BuddyError::Other(format!(
            "Couldn't join the video: {tail}"
        )))
    }
}
