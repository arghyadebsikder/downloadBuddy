//! Video sites: what a link offers (resolver), yt-dlp, FFmpeg and the tools manager.
pub mod cookiefile;
pub mod ffmpeg;
pub mod presets;
pub mod preview;
pub mod proc;
pub mod resolver;
pub mod sites;
pub mod tools;
pub mod warm;
pub mod ytdlp;

/// How a yt-dlp run ended.
pub struct MediaExit {
    pub exit_code: i32,
    pub stderr_tail: String,
}

/// Runs yt-dlp for the engine where it can't be started as a program (Android). The calls block;
/// the engine makes them on a blocking thread. The backend adds the JavaScript runtime and FFmpeg.
pub trait MediaBackend: Send + Sync {
    /// Runs yt-dlp to the end: its stdout, or its stderr when it failed.
    fn info(&self, process_id: &str, args: Vec<String>) -> Result<String, String>;
    /// Runs a download, giving `on_line` each line of stdout as it arrives.
    fn download(
        &self,
        process_id: &str,
        args: Vec<String>,
        on_line: Box<dyn Fn(&str) + Send + Sync>,
    ) -> MediaExit;
    /// Stops the run with this id (nothing happens if there is none).
    fn cancel(&self, process_id: &str);
}
