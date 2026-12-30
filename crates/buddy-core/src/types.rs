use crate::error::ErrorInfo;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

pub type DownloadId = Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Queued,
    Probing,
    Downloading,
    Verifying,
    Waiting,
    LinkExpired,
    Paused,
    Completed,
    Failed,
}

impl State {
    pub fn as_str(self) -> String {
        serde_json::to_value(self)
            .unwrap()
            .as_str()
            .unwrap()
            .to_string()
    }
    pub fn parse(s: &str) -> State {
        serde_json::from_value(serde_json::Value::String(s.into())).unwrap_or(State::Paused)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WaitReason {
    Retry,
    Network,
    DiskSpace,
    /// Held back by the app (waiting for Wi-Fi, the charger...).
    Constraint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Video,
    Music,
    Documents,
    Compressed,
    Programs,
    Images,
    #[default]
    Other,
}

/// How a download is carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A plain file over HTTP, split into segments.
    #[default]
    Http,
    /// An HLS or DASH stream, downloaded segment by segment.
    Stream,
    /// A page handled by yt-dlp.
    Media,
    /// A BitTorrent download into its own folder.
    Torrent,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Http => "http",
            Kind::Stream => "stream",
            Kind::Media => "media",
            Kind::Torrent => "torrent",
        }
    }
    pub fn parse(s: &str) -> Kind {
        match s {
            "stream" => Kind::Stream,
            "media" => Kind::Media,
            "torrent" => Kind::Torrent,
            _ => Kind::Http,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HashAlgo {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checksum {
    pub algo: HashAlgo,
    pub hex: String,
}

/// A byte range of the file fetched by one connection. `end` is inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub start: u64,
    pub end: u64,
    pub done: u64,
    pub active: bool,
}

impl Segment {
    pub fn remaining(&self) -> u64 {
        (self.end - self.start)
            .saturating_add(1)
            .saturating_sub(self.done)
    }
}

/// What gets saved.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub id: DownloadId,
    pub url: String,
    pub final_url: Option<String>,
    pub file_name: String,
    pub dir: PathBuf,
    #[serde(default)]
    pub category: Category,
    pub size: Option<u64>,
    pub ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    #[serde(default)]
    pub mime: Option<String>,
    pub connections: u8,
    #[serde(default)]
    pub speed_limit: Option<u64>,
    pub segments: Vec<Segment>,
    pub state: State,
    pub error: Option<ErrorInfo>,
    #[serde(default)]
    pub wait_reason: Option<WaitReason>,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub next_retry_at: Option<i64>,
    #[serde(default)]
    pub checksum: Option<Checksum>,
    #[serde(default)]
    pub checksum_actual: Option<String>,
    #[serde(default)]
    pub queue_pos: f64,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    /// Extra request headers (Cookie, Referer...). Cleared when the download ends.
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub kind: Kind,
    /// What a Stream or Media download needs besides the url (quality, format...). JSON.
    #[serde(default)]
    pub spec: Option<serde_json::Value>,
    /// Where the finished file was published (a content URI on Android).
    #[serde(default)]
    pub location: Option<String>,
}

/// What the UI receives.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadView {
    pub id: DownloadId,
    pub url: String,
    pub file_name: String,
    pub dir: PathBuf,
    pub category: Category,
    pub size: Option<u64>,
    pub downloaded: u64,
    pub speed: u64,
    pub eta_secs: Option<u64>,
    pub state: State,
    pub error: Option<ErrorInfo>,
    pub wait_reason: Option<WaitReason>,
    pub attempt: u32,
    pub retry_at: Option<i64>,
    pub verify_progress: Option<f32>,
    pub connections_active: u8,
    pub resumable: bool,
    pub speed_limit: Option<u64>,
    pub queue_pos: f64,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    pub source: Option<String>,
    pub kind: Kind,
    /// "Merging...", "Converting..." while a media download finishes.
    pub stage: Option<String>,
    pub thumbnail: Option<String>,
    pub live: bool,
    /// Only while a finished torrent is uploading.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seeding: Option<SeedStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedStats {
    pub uploaded: u64,
    /// Uploaded divided by the size.
    pub ratio: f32,
    pub up_speed: u64,
    pub peers: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeInfo {
    pub final_url: String,
    pub size: Option<u64>,
    pub ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub mime: Option<String>,
    pub disposition_name: Option<String>,
    pub suggested_name: String,
    /// The name before a " 1" suffix was added to avoid a clash.
    pub base_name: String,
    pub digest: Option<Checksum>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddRequest {
    pub url: String,
    pub dir: Option<PathBuf>,
    pub file_name: Option<String>,
    pub connections: Option<u8>,
    pub start: bool,
    /// Start right away even if the queue is full.
    pub start_now: bool,
    pub headers: Vec<(String, String)>,
    pub source: Option<String>,
    /// Hex checksum the finished file must match (algorithm is detected from its length).
    pub checksum: Option<String>,
    /// A stream or media download: `spec` says what to fetch.
    pub kind: Kind,
    pub spec: Option<serde_json::Value>,
    /// The file name is already taken: delete that file and use the name as it is.
    pub replace_existing: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressItem {
    pub id: DownloadId,
    pub downloaded: u64,
    /// Streams and media only: the estimated total size, which sharpens as it goes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    pub speed: u64,
    pub eta_secs: Option<u64>,
    pub connections_active: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seeding: Option<SeedStats>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogLine {
    pub ts: i64,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadDetails {
    pub view: DownloadView,
    pub final_url: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub mime: Option<String>,
    pub checksum_expected: Option<String>,
    pub checksum_actual: Option<String>,
    pub segments: Vec<Segment>,
    pub log: Vec<LogLine>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "result", rename_all = "camelCase")]
pub enum RefreshOutcome {
    Accepted,
    Mismatch { reason: String },
}

/// Events flowing out of the engine.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum Event {
    Added(DownloadView),
    /// A full, fresh view whenever the state (or anything slow-changing) changes.
    State(DownloadView),
    Progress(Vec<ProgressItem>),
    Verify {
        id: DownloadId,
        progress: f32,
    },
    Network {
        online: bool,
    },
    /// Everything a schedule started has finished and the rule asks for something to happen.
    QueueFinished {
        action: crate::schedule::FinishAction,
    },
    Notice {
        id: DownloadId,
        message: String,
    },
    Removed {
        id: DownloadId,
    },
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
