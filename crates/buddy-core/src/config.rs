use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    /// Which generation of defaults this file was written by (see `Config::load`).
    #[serde(default = "no_version")]
    pub settings_version: u32,
    pub download_dir: PathBuf,
    pub max_connections: u8, // 1..=16
    pub max_active: u8,      // 1..=10
    pub min_segment: u64,    // bytes, never split below this
    pub user_agent: String,
    pub theme: String, // system | light | dark
    pub close_to_tray: bool,
    pub auto_resume: bool,
    pub keep_awake: bool,
    pub verify_files: bool,
    pub retry_attempts: u32, // 0 = forever
    pub connect_timeout_s: u64,
    pub read_timeout_s: u64,
    pub speed_limit: Option<u64>, // bytes/s
    pub category_folders: bool,
    /// Browser integration (v0.3): defaults sent to the extension, and whether captures ask first.
    pub ask_before_captured: bool,
    pub capture_extensions: Vec<String>,
    pub capture_min_size: u64,
    pub capture_excluded_sites: Vec<String>,
    pub capture_private: bool,
    /// Video sites (v0.4): defaults of the Media dialog.
    pub media_quality: crate::media::presets::Preset,
    pub media_container: String, // mp4 | mkv | webm
    pub media_subs: bool,
    /// Give yt-dlp the browser's cookies for the page (for sites that need a sign-in).
    pub media_cookies: bool,
    pub ytdlp_auto_update: bool,
    /// Keep uploading a finished torrent until this much times its size is sent (0 = don't).
    pub torrent_ratio: f32,
    /// Stop uploading after this many minutes even if the ratio isn't reached (0 = no limit).
    pub torrent_seed_minutes: u32,
    /// Find torrent peers without a tracker.
    pub torrent_dht: bool,
    /// Timed rules for the queue.
    pub schedules: Vec<crate::schedule::Schedule>,
    /// Desktop: start (in the tray) when the user signs in.
    pub start_with_system: bool,
    /// Folder for downloads.json / settings. None = nothing is saved (tests, CLI).
    #[serde(skip)]
    pub data_dir: Option<PathBuf>,
    /// The FFmpeg to join streams with, when it isn't one the tools lookup can find (Android).
    #[serde(skip)]
    pub ffmpeg_path: Option<PathBuf>,
    /// Extra environment for it, such as LD_LIBRARY_PATH.
    #[serde(skip)]
    pub ffmpeg_env: Vec<(String, String)>,
    /// A hold already in force when the engine starts (see `set_hold`), so nothing starts first.
    #[serde(skip)]
    pub hold: Option<String>,
}

/// File types the browser extension captures by default.
pub fn default_capture_extensions() -> Vec<String> {
    "zip rar 7z gz tgz bz2 xz tar iso img exe msi dmg pkg deb rpm apk appimage mp4 mkv avi mov webm flv wmv mp3 flac wav m4a aac ogg pdf epub doc docx xls xlsx ppt pptx torrent"
        .split(' ')
        .map(String::from)
        .collect()
}

/// A settings file without the field was written before it existed.
fn no_version() -> u32 {
    0
}

/// Bumped when a default changes in a way existing installs should pick up too.
/// 2: downloads are sorted into Video / Music / Documents... folders, and the app runs in the tray.
pub const SETTINGS_VERSION: u32 = 2;

impl Default for Config {
    fn default() -> Self {
        Self {
            settings_version: SETTINGS_VERSION,
            download_dir: dirs::download_dir().unwrap_or_else(|| PathBuf::from(".")),
            max_connections: 8,
            max_active: 3,
            min_segment: 1024 * 1024,
            user_agent: format!("DownloadBuddy/{}", env!("CARGO_PKG_VERSION")),
            theme: "system".into(),
            close_to_tray: true,
            auto_resume: true,
            keep_awake: true,
            verify_files: true,
            retry_attempts: 10,
            connect_timeout_s: 30,
            read_timeout_s: 60,
            speed_limit: None,
            category_folders: true,
            ask_before_captured: false,
            capture_extensions: default_capture_extensions(),
            capture_min_size: 1_048_576,
            capture_excluded_sites: vec![],
            capture_private: false,
            media_quality: crate::media::presets::Preset::Best,
            media_container: "mp4".into(),
            media_subs: false,
            media_cookies: true,
            ytdlp_auto_update: true,
            torrent_ratio: 1.0,
            torrent_seed_minutes: 60,
            torrent_dht: true,
            schedules: vec![],
            start_with_system: true,
            data_dir: None,
            ffmpeg_path: None,
            ffmpeg_env: vec![],
            hold: None,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Self {
        // Editors on Windows like to add a byte-order mark; JSON parsers don't.
        let mut c: Self = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default();
        // Settings saved by an older version stored the old defaults explicitly, so a new
        // default would never reach them: switch those on once, and leave later choices alone.
        if c.settings_version < 2 {
            c.category_folders = true;
            c.close_to_tray = true;
            c.start_with_system = true;
        }
        c.settings_version = SETTINGS_VERSION;
        c
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, serde_json::to_string_pretty(self).unwrap())
    }

    /// Checks ranges and the download folder; returns a plain-language error.
    pub fn validate(&mut self) -> Result<(), String> {
        if !(1..=16).contains(&self.max_connections) {
            return Err("Connections per download must be between 1 and 16.".into());
        }
        if !(1..=10).contains(&self.max_active) {
            return Err("Simultaneous downloads must be between 1 and 10.".into());
        }
        if self.retry_attempts > 1000
            || !(1..=600).contains(&self.connect_timeout_s)
            || !(1..=600).contains(&self.read_timeout_s)
        {
            return Err("Timeouts must be between 1 and 600 seconds.".into());
        }
        if !["mp4", "mkv", "webm"].contains(&self.media_container.as_str()) {
            return Err("The video file type must be MP4, MKV or WebM.".into());
        }
        if !(0.0..=100.0).contains(&self.torrent_ratio) {
            return Err("The torrent upload ratio must be between 0 and 100.".into());
        }
        let time = |t: &str| crate::schedule::parse_time(t).is_some();
        if self
            .schedules
            .iter()
            .any(|r| !time(&r.start) || r.stop.as_deref().is_some_and(|s| !time(s)))
        {
            return Err("Schedule times must look like 01:00.".into());
        }
        std::fs::create_dir_all(&self.download_dir)
            .map_err(|_| "The download folder can't be created.".to_string())?;
        let probe = self.download_dir.join(".buddy-write-test");
        std::fs::write(&probe, b"")
            .map_err(|_| "The download folder isn't writable.".to_string())?;
        let _ = std::fs::remove_file(probe);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_settings_with_a_bom() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        std::fs::write(&p, "\u{feff}{\"maxActive\": 5}").unwrap();
        assert_eq!(Config::load(&p).max_active, 5);
    }

    #[test]
    fn old_settings_get_the_new_defaults_once() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.json");
        std::fs::write(
            &p,
            "{\"categoryFolders\": false, \"closeToTray\": false, \"startWithSystem\": false, \"maxActive\": 5}",
        )
        .unwrap();
        let c = Config::load(&p);
        assert!(c.category_folders && c.close_to_tray && c.start_with_system);
        assert_eq!(c.max_active, 5);
        // Saved again by this version: a later choice to turn it off is kept.
        let mut c = c;
        c.category_folders = false;
        c.save(&p).unwrap();
        assert!(!Config::load(&p).category_folders);
    }

    #[test]
    fn new_installs_sort_into_folders() {
        let c = Config::default();
        assert!(c.category_folders && c.close_to_tray && c.start_with_system);
    }

    #[test]
    fn validates_ranges() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = Config {
            download_dir: dir.path().into(),
            ..Default::default()
        };
        assert!(c.validate().is_ok());
        c.max_connections = 17;
        assert!(c.validate().is_err());
        c.max_connections = 8;
        c.max_active = 0;
        assert!(c.validate().is_err());
    }
}
