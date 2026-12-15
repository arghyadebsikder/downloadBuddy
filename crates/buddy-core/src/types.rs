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
    Paused,
    Completed,
    Failed,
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
        (self.end - self.start).saturating_add(1).saturating_sub(self.done)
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
    pub size: Option<u64>,
    pub ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub connections: u8,
    pub segments: Vec<Segment>,
    pub state: State,
    pub error: Option<ErrorInfo>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    /// Extra request headers (Cookie, Referer... arrive with the browser extension in v0.3).
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    #[serde(default)]
    pub source: Option<String>,
}

/// What the UI receives.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadView {
    pub id: DownloadId,
    pub url: String,
    pub file_name: String,
    pub dir: PathBuf,
    pub size: Option<u64>,
    pub downloaded: u64,
    pub speed: u64,
    pub eta_secs: Option<u64>,
    pub state: State,
    pub error: Option<ErrorInfo>,
    pub connections_active: u8,
    pub resumable: bool,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    pub source: Option<String>,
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
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddRequest {
    pub url: String,
    pub dir: Option<PathBuf>,
    pub file_name: Option<String>,
    pub connections: Option<u8>,
    pub start: bool,
    pub headers: Vec<(String, String)>,
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressItem {
    pub id: DownloadId,
    pub downloaded: u64,
    pub speed: u64,
    pub eta_secs: Option<u64>,
    pub connections_active: u8,
}

/// Events flowing out of the engine.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum Event {
    Added(DownloadView),
    State { id: DownloadId, state: State, error: Option<ErrorInfo>, file_name: Option<String>, size: Option<u64> },
    Progress(Vec<ProgressItem>),
    Removed { id: DownloadId },
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}
