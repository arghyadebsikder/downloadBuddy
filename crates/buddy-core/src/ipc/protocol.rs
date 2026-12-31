//! Message protocol v1 between the browser extension (through buddy-host) and the app.
//! Every message is one JSON object; replies carry `re` with the request's `id`.
use crate::Config;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const PROTOCOL: u32 = 1;
pub const MAX_LINKS: usize = 5000;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RequestContext {
    pub url: String,
    pub final_url: Option<String>,
    pub referrer: Option<String>,
    pub file_name: Option<String>,
    pub mime: Option<String>,
    pub size: Option<u64>,
    pub cookies: Option<String>,
    pub user_agent: String,
    pub incognito: bool,
    pub browser: String,
    /// "Download later": add it paused. None means start now.
    pub start: Option<bool>,
    /// The person already said yes in the browser's own dialog: don't ask again in the app.
    pub confirmed: bool,
    /// The file name is already taken: delete the old file and use the name.
    pub replace_existing: bool,
    /// A folder the person picked in the browser's window (None: the usual download folder).
    pub dir: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Link {
    pub url: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddBatch {
    pub links: Vec<Link>,
    pub referrer: Option<String>,
    pub cookies: Option<String>,
    pub user_agent: String,
    pub browser: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hello {
    pub ext_version: String,
    pub browser: String,
    pub protocol: u32,
}

/// What the app tells the extension to use until the user changes it there.
pub fn ext_defaults(c: &Config) -> Value {
    json!({
        "captureEnabled": true,
        "pausedUntil": null,
        "extensions": c.capture_extensions,
        "minSizeBytes": c.capture_min_size,
        "excludedSites": c.capture_excluded_sites,
        "capturePrivate": c.capture_private,
        "askBeforeDownload": c.ask_before_download,
    })
}

pub fn ok(id: &Value, payload: Value) -> Value {
    json!({ "v": PROTOCOL, "re": id, "ok": true, "payload": payload })
}

pub fn err(id: &Value, code: &str, message: &str) -> Value {
    json!({ "v": PROTOCOL, "re": id, "ok": false, "error": { "code": code, "message": message } })
}

pub fn push(kind: &str, payload: Value) -> Value {
    json!({ "v": PROTOCOL, "type": kind, "payload": payload })
}

/// Known browser names; anything else is "other".
pub fn browser_id(s: &str) -> &'static str {
    match s {
        "chrome" => "chrome",
        "edge" => "edge",
        "firefox" => "firefox",
        "brave" => "brave",
        "chromium" => "chromium",
        "vivaldi" => "vivaldi",
        "opera" => "opera",
        "librewolf" => "librewolf",
        _ => "other",
    }
}

pub fn browser_label(id: &str) -> &'static str {
    match id {
        "chrome" => "Chrome",
        "edge" => "Edge",
        "firefox" => "Firefox",
        "brave" => "Brave",
        "chromium" => "Chromium",
        "vivaldi" => "Vivaldi",
        "opera" => "Opera",
        "librewolf" => "LibreWolf",
        _ => "your browser",
    }
}
