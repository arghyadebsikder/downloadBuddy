//! yt-dlp: ask what a page offers, and download it. Arguments always go as a list (never through a
//! shell) and the link comes after `--` (or on its own line of standard input), so a link can't
//! be mistaken for an option.
use super::{
    ffmpeg,
    presets::Preset,
    proc,
    resolver::{base_name, is_youtube},
    sites::{self, LinkClass, Site},
    warm::{Answer, Warm},
    MediaBackend,
};
use crate::error::{BuddyError, Result};
use crate::http::naming;
use crate::http::task::Outcome;
use crate::stream::run::{container, place, work_dir};
use crate::stream::{drm_error, Progress};
use crate::types::DownloadId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{atomic::Ordering::Relaxed, Arc, Mutex},
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct Tools {
    pub ytdlp: PathBuf,
    pub ffmpeg: Option<PathBuf>,
    pub deno: Option<PathBuf>,
    /// Set when the shell runs yt-dlp itself; the paths above are then unused.
    pub backend: Option<Arc<dyn MediaBackend>>,
}

impl Tools {
    pub fn find(data_dir: Option<&Path>, backend: Option<&Arc<dyn MediaBackend>>) -> Option<Tools> {
        use super::tools::{find, Tool};
        if let Some(b) = backend {
            return Some(Tools {
                ytdlp: PathBuf::new(),
                ffmpeg: None,
                deno: None,
                backend: Some(b.clone()),
            });
        }
        Some(Tools {
            ytdlp: find(data_dir, Tool::YtDlp)?,
            ffmpeg: find(data_dir, Tool::Ffmpeg),
            deno: find(data_dir, Tool::Deno),
            backend: None,
        })
    }

    /// Options every yt-dlp run gets: where ffmpeg and the JavaScript runtime are.
    fn common(&self) -> Vec<String> {
        let mut a: Vec<String> = ["--no-warnings", "--no-colors", "--ignore-config"]
            .map(String::from)
            .into();
        if let Some(f) = &self.ffmpeg {
            a.push("--ffmpeg-location".into());
            a.push(f.to_string_lossy().into_owned());
        }
        if let Some(d) = &self.deno {
            a.push("--js-runtimes".into());
            a.push(format!("deno:{}", d.to_string_lossy()));
        }
        if let Some(p) = crate::http::proxy_arg() {
            a.push("--proxy".into());
            a.push(p); // "" = no proxy, even if the system has one
        }
        a
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormatInfo {
    pub id: String,
    pub ext: String,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub tbr: Option<f64>,
    pub size: Option<u64>,
    pub note: String,
    /// Sound channels (2 = stereo, 6 = 5.1).
    #[serde(default)]
    pub channels: Option<u32>,
    /// The shorter side of the picture (yt-dlp's `res`): 1080 for 1920x1080 and for a vertical
    /// 1080x1920. None when there is no picture. Sites often name no codec for a picture format.
    #[serde(default)]
    pub res: Option<u32>,
    /// The site says this format has no sound.
    #[serde(default)]
    pub silent: bool,
}

/// One line of the quality list: a resolution or an audio format, and about how big it will be.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Quality {
    pub preset: Preset,
    /// The picture height it gives (None for audio).
    pub height: Option<u32>,
    /// About how many bytes the download will be, when the site says.
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub id: String,
    pub title: String,
    pub uploader: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub live: bool,
    pub formats: Vec<FormatInfo>,
    /// Picture heights on offer, tallest first.
    pub heights: Vec<u32>,
    pub has_audio: bool,
    /// What the quality list offers: the best picture, each smaller resolution the video has,
    /// then the audio choices.
    #[serde(default)]
    pub qualities: Vec<Quality>,
    /// Subtitle languages uploaded by the author.
    pub subtitles: Vec<String>,
    pub url: String,
    pub drm: bool,
    /// The link also names a playlist (`list=`).
    pub playlist_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    pub id: String,
    pub url: String,
    pub title: String,
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistInfo {
    pub title: String,
    pub url: String,
    pub entries: Vec<PlaylistEntry>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Parsed {
    Media(MediaInfo),
    Playlist(PlaylistInfo),
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k)?.as_str().map(String::from)
}

fn codec(v: &Value, k: &str) -> Option<String> {
    s(v, k).filter(|c| c != "none")
}

fn blank(c: &Option<String>) -> bool {
    c.as_deref().map_or(true, str::is_empty)
}

/// How yt-dlp ranks codecs under `Preset::sort`: H.264 first, and when there is none (1440p and
/// 4K on YouTube) VP9 before AV1, which it measures to do.
fn vcodec_rank(c: &str) -> u8 {
    let c = c.to_ascii_lowercase();
    if c.starts_with("avc") || c.starts_with("h264") {
        0
    } else if c.starts_with("vp9") || c.starts_with("vp09") {
        1
    } else if c.starts_with("av01") || c.starts_with("av1") {
        2
    } else if c.starts_with("hev") || c.starts_with("hvc") || c.starts_with("h265") {
        3
    } else {
        4
    }
}

fn estimate(f: &FormatInfo, duration: Option<f64>) -> Option<u64> {
    f.size
        .or_else(|| Some((f.tbr? * 1000.0 / 8.0 * duration?) as u64))
}

/// The quality list. Each picture's shorter side is rounded up to the step people know (a 1920x804
/// film and a vertical 1080x1920 video are both "1080p"), and its size is that of the format the download will take: H.264 if there is one,
/// plus the sound track that goes with it.
pub fn qualities(formats: &[FormatInfo], duration: Option<f64>) -> Vec<Quality> {
    let mut sounds: Vec<&FormatInfo> = formats
        .iter()
        .filter(|f| f.res.is_none() && blank(&f.vcodec) && !blank(&f.acodec))
        .collect();
    let stereo: Vec<&FormatInfo> = sounds
        .iter()
        .copied()
        .filter(|f| f.channels.map_or(true, |c| c <= 2))
        .collect();
    if !stereo.is_empty() {
        sounds = stereo;
    }
    // AAC (m4a) first, then the biggest.
    let best_sound = |m4a_only: bool| {
        sounds
            .iter()
            .copied()
            .filter(|f| !m4a_only || f.ext == "m4a")
            .max_by_key(|f| (f.ext == "m4a", (f.tbr.unwrap_or(0.0) * 100.0) as i64))
    };
    let sound_size = best_sound(false).and_then(|f| estimate(f, duration));

    let mut steps: std::collections::BTreeMap<u32, Vec<&FormatInfo>> = Default::default();
    for f in formats {
        if let Some(r) = f.res {
            steps.entry(Preset::step_for(r)).or_default().push(f);
        }
    }
    let mut out = vec![];
    for (i, (step, fs)) in steps.iter().rev().enumerate() {
        // Formats that give no size are the ones only paying members get: leave them out.
        let sized: Vec<&FormatInfo> = fs.iter().copied().filter(|f| f.size.is_some()).collect();
        let pool = if sized.is_empty() { fs.clone() } else { sized };
        let pick = pool.into_iter().min_by_key(|f| {
            (
                std::cmp::Reverse(f.res),
                vcodec_rank(f.vcodec.as_deref().unwrap_or("")),
                std::cmp::Reverse((f.fps.unwrap_or(0.0) * 10.0) as i64),
                std::cmp::Reverse((f.tbr.unwrap_or(0.0) * 100.0) as i64),
            )
        });
        let size = pick.and_then(|f| {
            let video = estimate(f, duration)?;
            Some(
                video
                    + if blank(&f.acodec) {
                        sound_size.unwrap_or(0)
                    } else {
                        0
                    },
            )
        });
        out.push(Quality {
            preset: if i == 0 {
                Preset::Best
            } else {
                Preset::from_step(*step).unwrap_or(Preset::Best)
            },
            height: Some(*step),
            size,
        });
    }
    // Sites that don't say how tall the picture is still have a best one.
    if out.is_empty() && formats.iter().any(|f| !blank(&f.vcodec)) {
        out.push(Quality {
            preset: Preset::Best,
            height: None,
            size: None,
        });
    }
    if formats.iter().any(|f| !f.silent) {
        out.push(Quality {
            preset: Preset::AudioM4a,
            height: None,
            size: best_sound(true).and_then(|f| estimate(f, duration)),
        });
        // The MP3 is encoded at "best" (VBR 0): measured 240 kbit/s whatever the source.
        out.push(Quality {
            preset: Preset::AudioMp3,
            height: None,
            size: duration.map(|d| (d * 30_000.0) as u64),
        });
    }
    out
}

pub fn parse_info(v: &Value, page_url: &str) -> Result<Parsed> {
    if v.get("_type").and_then(Value::as_str) == Some("playlist") {
        let entries = v
            .get("entries")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|e| {
                        let url = s(e, "url").or_else(|| s(e, "webpage_url"))?;
                        Some(PlaylistEntry {
                            id: s(e, "id").unwrap_or_default(),
                            title: s(e, "title").unwrap_or_else(|| url.clone()),
                            duration: e.get("duration").and_then(Value::as_f64),
                            url,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        return Ok(Parsed::Playlist(PlaylistInfo {
            title: s(v, "title").unwrap_or_else(|| "Playlist".into()),
            url: s(v, "webpage_url").unwrap_or_else(|| page_url.into()),
            entries,
        }));
    }
    let mut formats = vec![];
    for f in v
        .get("formats")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(id) = s(f, "format_id") else {
            continue;
        };
        let ext = s(f, "ext").unwrap_or_default();
        if ext == "mhtml" {
            continue; // storyboards
        }
        let side = |k: &str| f.get(k).and_then(Value::as_u64).filter(|n| *n > 0);
        let res = match (side("width"), side("height")) {
            (Some(w), Some(h)) => Some(w.min(h) as u32),
            (w, h) => h.or(w).map(|n| n as u32),
        };
        formats.push(FormatInfo {
            res: res.filter(|_| f.get("vcodec").and_then(Value::as_str) != Some("none")),
            silent: f.get("acodec").and_then(Value::as_str) == Some("none"),
            id,
            ext,
            height: f.get("height").and_then(Value::as_u64).map(|h| h as u32),
            fps: f.get("fps").and_then(Value::as_f64),
            vcodec: codec(f, "vcodec"),
            acodec: codec(f, "acodec"),
            tbr: f.get("tbr").and_then(Value::as_f64),
            size: f
                .get("filesize")
                .or_else(|| f.get("filesize_approx"))
                .and_then(Value::as_f64)
                .map(|x| x as u64),
            note: s(f, "format_note").unwrap_or_default(),
            channels: f
                .get("audio_channels")
                .and_then(Value::as_u64)
                .map(|c| c as u32),
        });
    }
    let drm = !v
        .get("formats")
        .and_then(Value::as_array)
        .map_or(true, |a| a.is_empty())
        && v["formats"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f.get("has_drm").and_then(Value::as_bool) == Some(true));
    let mut heights: Vec<u32> = formats.iter().filter_map(|f| f.res).collect();
    heights.sort_unstable_by(|a, b| b.cmp(a));
    heights.dedup();
    let has_audio = formats.iter().any(|f| !f.silent);
    let duration = v.get("duration").and_then(Value::as_f64);
    let qualities = qualities(&formats, duration);
    let subtitles = v
        .get("subtitles")
        .and_then(Value::as_object)
        .map(|o| o.keys().filter(|k| *k != "live_chat").cloned().collect())
        .unwrap_or_default();
    let playlist_url = url::Url::parse(page_url)
        .ok()
        .filter(|u| u.query_pairs().any(|(k, _)| k == "list"))
        .map(|u| u.to_string());
    Ok(Parsed::Media(MediaInfo {
        id: s(v, "id").unwrap_or_default(),
        title: s(v, "title").unwrap_or_else(|| "video".into()),
        uploader: s(v, "uploader").or_else(|| s(v, "channel")),
        duration,
        thumbnail: s(v, "thumbnail"),
        live: v.get("is_live").and_then(Value::as_bool).unwrap_or(false),
        formats,
        heights,
        has_audio,
        qualities,
        subtitles,
        url: s(v, "webpage_url").unwrap_or_else(|| page_url.into()),
        drm,
        playlist_url,
    }))
}

/// What yt-dlp's error text means for the user.
pub fn map_error(stderr: &str) -> BuddyError {
    let l = stderr.to_lowercase();
    let has = |xs: &[&str]| xs.iter().any(|x| l.contains(x));
    let coded = |c: &str, m: &str| BuddyError::Coded(c.into(), m.into());
    if has(&["drm protected", "drm-protected", "has drm"]) {
        drm_error()
    } else if has(&["unsupported url"]) {
        coded("E_UNSUPPORTED", "This page isn't supported.")
    } else if has(&[
        "sign in to confirm",
        "not a bot",
        "login required",
        "private video",
        "members-only",
        "confirm your age",
        "this video is only available for registered",
        "use --cookies",
    ]) {
        coded(
            "E_SIGN_IN",
            "This site wants you to be signed in. Sign in with your browser, then add the video again from the extension.",
        )
    } else if has(&[
        "video unavailable",
        "has been removed",
        "this video is not available",
        "is no longer available",
    ]) {
        coded("E_UNAVAILABLE", "This video isn't available any more.")
    } else if has(&["http error 429", "too many requests"]) {
        BuddyError::Throttled {
            code: 429,
            retry_after: None,
        }
    } else if has(&["http error 403"]) {
        BuddyError::Http(403)
    } else if has(&["timed out"]) {
        BuddyError::Timeout
    } else if has(&[
        "getaddrinfo failed",
        "name or service not known",
        "temporary failure in name resolution",
        "nodename nor servname",
    ]) {
        BuddyError::Dns
    } else if has(&[
        "connection reset",
        "connection aborted",
        "remote end closed",
        "unable to connect",
        "connection refused",
    ]) {
        BuddyError::Reset
    } else if has(&[
        "ffmpeg is not installed",
        "ffmpeg not found",
        "ffprobe and ffmpeg not found",
        "postprocessing: ffmpeg",
    ]) {
        coded(
            "E_TOOLS_MISSING",
            "This needs FFmpeg. Install it from the setup dialog, then resume.",
        )
    } else if has(&["no space left", "not enough space"]) {
        BuddyError::DiskFull
    } else {
        let line = stderr
            .lines()
            .rev()
            .find(|l| l.contains("ERROR"))
            .unwrap_or_else(|| stderr.lines().last().unwrap_or("yt-dlp failed"));
        BuddyError::Other(
            line.trim()
                .trim_start_matches("ERROR:")
                .trim()
                .chars()
                .take(300)
                .collect(),
        )
    }
}

/// How long one lookup may take.
const LOOKUP: Duration = Duration::from_secs(90);

/// For lookups: YouTube's player for Apple's headset needs no JavaScript. The normal way also solves
/// a puzzle in JavaScript, which takes most of a minute on a phone. This one takes no cookies and
/// YouTube can refuse it, so when it fails the normal way is tried. Downloads stay on the normal
/// way: YouTube turns down many of this one's file addresses (403).
const QUICK: [&str; 2] = ["--extractor-args", "youtube:player_client=visionos"];

/// Adds the quick way to a command: options go before the "--" that ends them.
fn with_quick(mut args: Vec<String>) -> Vec<String> {
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    args.splice(end..end, QUICK.map(String::from));
    args
}

/// A failure that asking another way might not meet: not one of the network, the disk, a link
/// yt-dlp knows nothing about or a missing tool.
fn another_way(e: &BuddyError) -> bool {
    !matches!(
        e,
        BuddyError::Timeout
            | BuddyError::Dns
            | BuddyError::Reset
            | BuddyError::Throttled { .. }
            | BuddyError::DiskFull
    ) && !matches!(e.code().as_str(), "E_UNSUPPORTED" | "E_TOOLS_MISSING")
}

/// The lookup command without the link.
fn info_args(
    tools: &Tools,
    cookies: Option<&Path>,
    headers: &[(String, String)],
    playlist: bool,
    quick: bool,
) -> Vec<String> {
    let mut args = tools.common();
    args.extend(["-J".into()]);
    if playlist {
        args.push("--flat-playlist".into());
    } else {
        args.push("--no-playlist".into());
    }
    add_request_options(&mut args, cookies, headers);
    if quick {
        args = with_quick(args);
    }
    args
}

/// The same, for a yt-dlp that reads the link from its input.
fn waiting_args(mut args: Vec<String>) -> Vec<String> {
    args.extend(["--batch-file".into(), "-".into()]);
    args
}

/// Starts a yt-dlp that waits for the next ordinary lookup: one video, no cookies or headers.
pub fn prepare(tools: &Tools, warm: &Warm) {
    if tools.backend.is_none() {
        let args = waiting_args(info_args(tools, None, &[], false, true));
        warm.prepare(&tools.ytdlp, &args);
    }
}

/// The lookup by the yt-dlp that is already waiting, when there is one for these arguments.
/// None: do it the normal way.
async fn ask_waiting(
    warm: &Warm,
    tools: &Tools,
    args: &[String],
    url: &str,
) -> Option<Result<Parsed>> {
    // It reads one link per line, and a character outside ASCII could be read wrongly.
    if !url.is_ascii() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let args = waiting_args(args.to_vec());
    let found = match warm.ask(&tools.ytdlp, &args, url, LOOKUP).await? {
        Answer::TimedOut => Some(Err(BuddyError::Timeout)),
        Answer::Done(out) if out.status.success() => parse_json(&out.stdout, url).ok().map(Ok),
        Answer::Done(out) => {
            // Without a word from yt-dlp about the link, something else went wrong.
            let said = String::from_utf8_lossy(&out.stderr);
            said.contains("ERROR:").then(|| Err(map_error(&said)))
        }
    };
    warm.prepare(&tools.ytdlp, &args); // for the next one
    found
}

/// A page of no known video site can hold a YouTube video, and a Reddit or X post can point to one.
/// The other video sites show their own.
fn may_lead_to_youtube(url: &str) -> bool {
    if sites::classify(url) == LinkClass::Other {
        return true;
    }
    let site = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().and_then(sites::site_of));
    matches!(site, Some(Site::Reddit | Site::Twitter))
}

/// Asks yt-dlp about a link (one video, or a playlist when the link is one).
pub async fn info(
    tools: &Tools,
    url: &str,
    cookies: Option<&Path>,
    headers: &[(String, String)],
    playlist: bool,
    warm: Option<&Warm>,
) -> Result<Parsed> {
    // It only changes how YouTube is asked, so every site's lookup carries it and the waiting
    // program fits them all.
    let quick = !playlist && cookies.is_none();
    let args = info_args(tools, cookies, headers, playlist, quick);
    let youtube = is_youtube(url) || may_lead_to_youtube(url);
    match look_up(tools, url, args, cookies, warm).await {
        Err(e) if quick && youtube && another_way(&e) => {
            let args = info_args(tools, cookies, headers, playlist, false);
            look_up(tools, url, args, cookies, None).await
        }
        found => found,
    }
}

/// One lookup run.
async fn look_up(
    tools: &Tools,
    url: &str,
    mut args: Vec<String>,
    cookies: Option<&Path>,
    warm: Option<&Warm>,
) -> Result<Parsed> {
    if let Some(w) = warm.filter(|_| tools.backend.is_none() && cookies.is_none()) {
        if let Some(found) = ask_waiting(w, tools, &args, url).await {
            return found;
        }
    }
    args.push("--".into());
    args.push(url.into());
    if let Some(b) = &tools.backend {
        let out = backend_info(b.clone(), args).await?;
        return parse_json(out.as_bytes(), url);
    }
    let out = tokio::time::timeout(
        LOOKUP,
        proc::command(&tools.ytdlp)
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .map_err(|_| BuddyError::Timeout)?
    .map_err(|e| BuddyError::Io(format!("couldn't start yt-dlp: {e}")))?;
    if !out.status.success() {
        return Err(map_error(&String::from_utf8_lossy(&out.stderr)));
    }
    parse_json(&out.stdout, url)
}

fn parse_json(stdout: &[u8], url: &str) -> Result<Parsed> {
    let v: Value = serde_json::from_slice(stdout)
        .map_err(|_| BuddyError::Other("yt-dlp gave an answer we can't read.".into()))?;
    parse_info(&v, url)
}

/// Cancels a backend run that is dropped before it ends (the caller gave up waiting).
struct CancelOnDrop(Arc<dyn MediaBackend>, Option<String>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(id) = self.1.take() {
            self.0.cancel(&id);
        }
    }
}

async fn backend_info(b: Arc<dyn MediaBackend>, args: Vec<String>) -> Result<String> {
    let pid = format!("info-{}", uuid::Uuid::new_v4().simple());
    let mut guard = CancelOnDrop(b.clone(), Some(pid.clone()));
    let run = tokio::task::spawn_blocking(move || b.info(&pid, args));
    let r = tokio::time::timeout(LOOKUP, run)
        .await
        .map_err(|_| BuddyError::Timeout)?
        .map_err(|e| BuddyError::Other(e.to_string()))?;
    guard.1 = None;
    r.map_err(|stderr| map_error(&stderr))
}

fn add_request_options(
    args: &mut Vec<String>,
    cookies: Option<&Path>,
    headers: &[(String, String)],
) {
    if let Some(c) = cookies {
        args.push("--cookies".into());
        args.push(c.to_string_lossy().into_owned());
    }
    for (k, v) in headers {
        match k.to_lowercase().as_str() {
            "referer" => args.extend(["--referer".into(), v.clone()]),
            "user-agent" => args.extend(["--user-agent".into(), v.clone()]),
            _ => {}
        }
    }
}

/// What the user chose in the Media dialog (stored in the download's `spec`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MediaSpec {
    pub preset: Preset,
    /// A format picked from "More formats" (like "137+140"); beats the preset.
    pub format_id: Option<String>,
    pub container: String,
    pub subs: bool,
    pub sub_langs: String,
    pub title: Option<String>,
    pub thumbnail: Option<String>,
    pub live: bool,
}

impl Default for MediaSpec {
    fn default() -> Self {
        MediaSpec {
            preset: Preset::Best,
            format_id: None,
            container: "mp4".into(),
            subs: false,
            sub_langs: "en.*,en".into(),
            title: None,
            thumbnail: None,
            live: false,
        }
    }
}

pub struct MediaJob {
    pub id: DownloadId,
    pub url: String,
    pub spec: MediaSpec,
    pub dir: PathBuf,
    /// The name we picked, like "My video.mp4"; yt-dlp decides the real extension.
    pub file_name: String,
    pub headers: Vec<(String, String)>,
    pub tools: Tools,
    pub data_dir: Option<PathBuf>,
    pub rate: Option<u64>,
    pub connections: u8,
    pub prog: Arc<Progress>,
    /// Joins and converts live recordings.
    pub ffmpeg: Option<PathBuf>,
    pub ffmpeg_env: Vec<(String, String)>,
    /// "Stop recording": ends a live recording and keeps what was saved.
    pub finish: CancellationToken,
}

/// The download command's arguments (everything but the program).
pub fn download_args(j: &MediaJob, cookies: Option<&Path>) -> Vec<String> {
    let mut a = j.tools.common();
    let stem = j
        .file_name
        .rsplit_once('.')
        .map_or(&*j.file_name, |(s, _)| s);
    a.extend(
        [
            "--newline",
            "--progress",
            "--no-playlist",
            "--retries",
            "10",
            "--fragment-retries",
            "10",
            "--progress-template",
            "download:BUDDY %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s",
            "--print",
            "after_move:BUDDYFILE %(filepath)s",
        ]
        .map(String::from),
    );
    // The same answer in a file, always UTF-8: the console may turn a title with accents or
    // emoji into bytes this program can't read, and then the name above never arrives.
    a.extend([
        "--print-to-file".into(),
        "after_move:%(filepath)s".into(),
        saved_file(j).to_string_lossy().into_owned(),
    ]);
    if !j.spec.live {
        // The link may have been added before anything knew whether it is live (see
        // `run_download`). Neither print makes this a dry run: both come with the download.
        a.extend(["--print".into(), "before_dl:BUDDYLIVE %(is_live)s".into()]);
    }
    if unnamed(&j.spec) {
        a.extend([
            "--print-to-file".into(),
            // As JSON: a title can hold line breaks.
            "before_dl:%(title)j".into(),
            title_file(j).to_string_lossy().into_owned(),
        ]);
    }
    a.extend([
        "--concurrent-fragments".into(),
        j.connections.clamp(1, 16).to_string(),
    ]);
    // A picked format may be picture only, so add the best sound. yt-dlp drops the
    // extra audio when the format already has its own.
    let selector = match &j.spec.format_id {
        Some(id) if id.contains('+') => id.clone(),
        Some(id) => format!("{id}+ba[audio_channels<=?2]/{id}+ba/{id}"),
        None if j.spec.live => j.spec.preset.live_selector(),
        None => j.spec.preset.selector(),
    };
    a.extend(["-f".into(), selector]);
    // Among the formats the selector allows, take the resolution asked for, then the codecs every
    // player can play. A format picked by hand still gets a sound track that plays in an MP4.
    let sort = match &j.spec.format_id {
        Some(_) => Some("acodec:aac".to_string()),
        None => j.spec.preset.sort(),
    };
    if let Some(sort) = sort {
        a.extend(["-S".into(), sort]);
    }
    let audio = j
        .spec
        .preset
        .audio_format()
        .filter(|_| j.spec.format_id.is_none());
    if j.spec.live {
        // FFmpeg writes one growing MPEG-TS file, which still plays when the run is killed.
        // It is converted afterwards (see `record`).
        a.extend(
            [
                "--downloader",
                "m3u8:ffmpeg",
                "--hls-use-mpegts",
                // Write as it arrives: what FFmpeg still buffers is lost when it is killed.
                "--downloader-args",
                "ffmpeg_o:-flush_packets 1",
                "--fixup",
                "never",
            ]
            .map(String::from),
        );
    } else if let Some(af) = audio {
        a.extend([
            "-x".into(),
            "--audio-format".into(),
            af.into(),
            "--audio-quality".into(),
            "0".into(),
        ]);
    } else {
        a.extend(["--merge-output-format".into(), j.spec.container.clone()]);
    }
    if j.spec.subs && !j.spec.live {
        a.extend([
            "--write-subs".into(),
            "--sub-langs".into(),
            j.spec.sub_langs.clone(),
        ]);
        let ffmpeg = j.tools.ffmpeg.is_some() || j.tools.backend.is_some();
        if ffmpeg && j.spec.preset.audio_format().is_none() {
            a.push("--embed-subs".into());
        }
    }
    if let Some(r) = j.rate {
        a.extend(["--limit-rate".into(), r.to_string()]);
    }
    let dir = if j.spec.live {
        work_dir(&j.dir, &j.file_name)
    } else {
        j.dir.clone()
    };
    a.extend([
        "-P".into(),
        dir.to_string_lossy().into_owned(),
        "-o".into(),
        if j.spec.live {
            "rec.%(ext)s".into()
        } else if stem.is_empty() {
            "%(title).150B.%(ext)s".into()
        } else {
            format!("{stem}.%(ext)s")
        },
    ]);
    add_request_options(&mut a, cookies, &j.headers);
    a.push("--".into());
    a.push(j.url.clone());
    a
}

/// Where yt-dlp writes the path of the finished file for this download.
fn saved_file(j: &MediaJob) -> PathBuf {
    note_file(j, "saved")
}

/// Where it writes the video's title, for a download that was added without one.
fn title_file(j: &MediaJob) -> PathBuf {
    note_file(j, "title")
}

fn note_file(j: &MediaJob, kind: &str) -> PathBuf {
    j.data_dir
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join("tmp")
        .join(format!("{}.{kind}", j.id))
}

/// Added before anything knew the title, so it is saved as "video" until yt-dlp says it.
fn unnamed(spec: &MediaSpec) -> bool {
    spec.title.as_deref().is_none_or(|t| t.trim().is_empty())
}

/// The title yt-dlp wrote, on one line. The first: a post with several videos saves the first.
fn read_title(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let title: String = serde_json::from_str(text.lines().next()?).ok()?;
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}

/// Gives a finished file that was saved as "video" its real title, subtitle files with it.
/// Returns the name it has now.
fn retitle(j: &MediaJob, name: String, since: std::time::SystemTime) -> String {
    let (Some(title), Some((stem, ext))) = (read_title(&title_file(j)), name.rsplit_once('.'))
    else {
        return name;
    };
    let wanted = format!("{}.{ext}", base_name(Some(&title), stem));
    if wanted == name {
        return name;
    }
    let new = naming::unique_path(&j.dir, &wanted);
    let Some(new_name) = new.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return name;
    };
    if std::fs::rename(j.dir.join(&name), &new).is_err() {
        return name;
    }
    let new_stem = new_name.rsplit_once('.').map_or(&*new_name, |(s, _)| s);
    for f in std::fs::read_dir(&j.dir).into_iter().flatten().flatten() {
        let n = f.file_name().to_string_lossy().into_owned();
        let Some(rest) = n.strip_prefix(&format!("{stem}.")) else {
            continue;
        };
        let subtitle = [".vtt", ".srt", ".ass"].iter().any(|e| rest.ends_with(e));
        let fresh = f
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t >= since);
        let to = j.dir.join(format!("{new_stem}.{rest}"));
        if subtitle && fresh && !to.exists() {
            let _ = std::fs::rename(f.path(), to);
        }
    }
    new_name
}

/// What the file written by `--print-to-file` says: the last path in it.
fn read_saved_file(path: &Path) -> Option<String> {
    let text = std::fs::read(path).ok()?;
    String::from_utf8_lossy(&text)
        .lines()
        .map(|l| l.trim().trim_start_matches('\u{feff}'))
        .rfind(|l| !l.is_empty())
        .map(String::from)
}

/// Last resort when yt-dlp succeeded but named no file: the newest finished file in the folder
/// that was written since the run started, preferring the name we asked for.
fn find_saved(dir: &Path, stem: &str, since: std::time::SystemTime) -> Option<String> {
    let skip = [
        ".part", ".ytdl", ".temp", ".tmp", ".frag", ".json", ".vtt", ".srt",
    ];
    let mut best: Option<(bool, std::time::SystemTime, PathBuf)> = None;
    for f in std::fs::read_dir(dir).ok()?.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        if skip.iter().any(|x| lower.ends_with(x)) || lower.contains(".part-") {
            continue;
        }
        let Ok(meta) = f.metadata() else { continue };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 || modified < since {
            continue;
        }
        let named = !stem.is_empty() && name.starts_with(&format!("{stem}."));
        if best.as_ref().is_none_or(|b| (named, modified) > (b.0, b.1)) {
            best = Some((named, modified, f.path()));
        }
    }
    best.map(|b| b.2.to_string_lossy().into_owned())
}

#[derive(Debug, PartialEq)]
pub struct Prog {
    pub downloaded: u64,
    pub total: Option<u64>,
}

/// "BUDDY 1234 5678 NA" to numbers.
pub fn parse_progress(line: &str) -> Option<Prog> {
    let rest = line.strip_prefix("BUDDY ")?;
    let mut it = rest
        .split_whitespace()
        .map(|t| t.parse::<f64>().ok().map(|x| x as u64));
    let downloaded = it.next()??;
    let total = it.next().flatten().or_else(|| it.next().flatten());
    Some(Prog { downloaded, total })
}

pub async fn run_download(mut job: MediaJob, cancel: CancellationToken) -> Outcome {
    let since = std::time::SystemTime::now() - Duration::from_secs(5);
    // A recording on disk that an earlier run of this download made, after finding it to be live,
    // and didn't get to save. (Another's under the same name is none of its business.)
    let work = work_dir(&job.dir, &job.file_name);
    let mine = work.join(format!("{}.live", job.id));
    job.spec.live |= mine.is_file() && recording(&work).is_some();
    let mut run = if job.spec.live {
        record(&job, &cancel).await
    } else {
        match run_inner(&job, &cancel).await {
            Ok(Ran::Ended(saved)) => Ok(saved),
            // Added before the lookup could say so: record it the live way, under the same name.
            Ok(Ran::Live) => {
                job.spec.live = true;
                job.prog.bytes.store(0, Relaxed);
                job.prog.est.store(0, Relaxed);
                let _ = std::fs::create_dir_all(&work);
                let _ = std::fs::write(&mine, b"");
                record(&job, &cancel).await
            }
            Err(e) => Err(e),
        }
    };
    if unnamed(&job.spec) {
        run = run.map(|saved| saved.map(|(name, size)| (retitle(&job, name, since), size)));
    }
    let _ = std::fs::remove_file(title_file(&job));
    match run {
        Ok(Some((file_name, size))) => Outcome::Completed {
            file_name,
            size,
            checksum_actual: None,
        },
        Ok(None) => Outcome::Paused(vec![]),
        Err(e) => Outcome::Failed(e, vec![]),
    }
}

/// Records a live stream until it ends or is stopped (pause and "Stop recording" both keep the
/// file). Whatever way yt-dlp ends, what was recorded is saved.
async fn record(j: &MediaJob, cancel: &CancellationToken) -> Result<Option<(String, u64)>> {
    let work = work_dir(&j.dir, &j.file_name);
    let mut failed = None;
    // A recording left behind by a crash is saved, not recorded over.
    if recording(&work).is_none() {
        tokio::fs::create_dir_all(&work).await?;
        j.prog.live.store(true, Relaxed);
        let stop = cancel.child_token();
        // yt-dlp reports no progress while FFmpeg records: watch the file grow.
        let watch = async {
            let mut tick = tokio::time::interval(Duration::from_millis(500));
            loop {
                tokio::select! {
                    _ = j.finish.cancelled(), if !stop.is_cancelled() => stop.cancel(),
                    _ = tick.tick() => {
                        j.prog.bytes.store(recording(&work).map_or(0, |r| r.1), Relaxed);
                        j.prog.set_stage(Some("Recording live"));
                    }
                }
            }
        };
        failed = tokio::select! {
            r = fetch(j, &stop) => r.err(),
            _ = watch => None,
        };
        j.prog.live.store(false, Relaxed);
    }
    let Some((raw, _)) = recording(&work) else {
        let _ = tokio::fs::remove_dir_all(&work).await;
        return match failed {
            _ if cancel.is_cancelled() => Ok(None),
            Some(e) if !j.finish.is_cancelled() => Err(e),
            _ => Err(BuddyError::Other("Nothing was recorded.".into())),
        };
    };
    let (stem, want) = j
        .file_name
        .rsplit_once('.')
        .unwrap_or((&j.file_name, "mp4"));
    let codec: &[&str] = match want {
        "mp3" => &["-vn", "-c:a", "libmp3lame", "-q:a", "0"],
        "m4a" => &["-vn", "-c:a", "copy"],
        _ => &["-c", "copy"],
    };
    j.prog.set_stage(Some("Converting..."));
    let out = work.join(format!("final.{want}"));
    let converted = match &j.ffmpeg {
        Some(ff) => ffmpeg::mux(
            ff,
            &j.ffmpeg_env,
            std::slice::from_ref(&raw),
            &out,
            container(want),
            codec,
        )
        .await
        .is_ok(),
        None => false,
    };
    // A recording can't be made again: what can't be converted is kept as it is.
    let saved = if converted {
        place(&j.dir, &out, &j.file_name).await?
    } else {
        place(&j.dir, &raw, &format!("{stem}.ts")).await?
    };
    let _ = tokio::fs::remove_dir_all(&work).await;
    Ok(Some(saved))
}

/// The file a live recording is being written to, and its size.
fn recording(work: &Path) -> Option<(PathBuf, u64)> {
    std::fs::read_dir(work)
        .ok()?
        .flatten()
        .filter_map(|f| {
            let name = f.file_name().to_string_lossy().into_owned();
            // Not `metadata()` of the entry: on Windows that lags behind an open file.
            let len = std::fs::metadata(f.path()).ok()?.len();
            (name.starts_with("rec.") && !name.ends_with(".ytdl") && len > 0)
                .then(|| (f.path(), len))
        })
        .max_by_key(|r| r.1)
}

/// How an ordinary (not live) download ran.
enum Ran {
    /// The saved file's name and size, or None when cancelled.
    Ended(Option<(String, u64)>),
    /// It is a live stream and has to be recorded instead.
    Live,
}

async fn run_inner(j: &MediaJob, cancel: &CancellationToken) -> Result<Ran> {
    // Without it yt-dlp leaves the picture and the sound as two files and can't make MP3.
    if j.tools.ffmpeg.is_none() && j.tools.backend.is_none() {
        return Err(BuddyError::Coded(
            "E_TOOLS_MISSING".into(),
            "This needs FFmpeg. Install it in Settings > Media, then press Retry.".into(),
        ));
    }
    let since = std::time::SystemTime::now() - Duration::from_secs(5);
    let file = match fetch(j, cancel).await? {
        Fetched::File(f) => f,
        Fetched::Stopped => return Ok(Ran::Ended(None)),
        Fetched::Live => {
            let stem = j
                .file_name
                .rsplit_once('.')
                .map_or(&*j.file_name, |(s, _)| s);
            drop_partials(&j.dir, stem, since);
            return Ok(Ran::Live);
        }
    };
    let path = file.ok_or_else(|| {
        BuddyError::Other(
            "The download finished but the file couldn't be found. Press Retry.".into(),
        )
    })?;
    let size = tokio::fs::metadata(&path).await?.len();
    let name = Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Ran::Ended(Some((name, size))))
}

/// Is this one of yt-dlp's half-written files for `stem`: "stem.mp4.part",
/// "stem.f137.mp4.part-Frag3", "stem.mp4.ytdl"? Not one of "stem.2024.mp4".
fn partial_of(name: &str, stem: &str) -> bool {
    let Some(rest) = name.strip_prefix(stem).and_then(|r| r.strip_prefix('.')) else {
        return false;
    };
    let parts: Vec<&str> = rest.split('.').collect();
    let format = |p: &str| p.starts_with('f') && p.bytes().any(|b| b.is_ascii_digit());
    match parts
        .iter()
        .position(|p| *p == "ytdl" || *p == "part" || p.starts_with("part-"))
    {
        Some(1) => true,
        Some(2) => format(parts[0]),
        _ => false,
    }
}

/// Removes the half-written files of a run that was stopped to record instead.
fn drop_partials(dir: &Path, stem: &str, since: std::time::SystemTime) {
    if stem.is_empty() {
        return;
    }
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let partial = partial_of(&f.file_name().to_string_lossy(), stem);
        let fresh = f
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t >= since);
        if partial && fresh {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// Runs the download command once.
async fn fetch(j: &MediaJob, cancel: &CancellationToken) -> Result<Fetched> {
    // The browser's cookies for this one download, in a file only this user can read.
    let cookie_header = j
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("cookie"))
        .map(|(_, v)| v.clone());
    let cookie_file = match (
        &cookie_header,
        url::Url::parse(&j.url)
            .ok()
            .and_then(|u| u.host_str().map(String::from)),
    ) {
        (Some(c), Some(h)) => {
            let dir = j
                .data_dir
                .clone()
                .unwrap_or_else(std::env::temp_dir)
                .join("tmp");
            Some(super::cookiefile::write(&dir, &h, c)?)
        }
        _ => None,
    };
    let args = download_args(j, cookie_file.as_ref().map(|c| c.path()));
    let saved = saved_file(j);
    if let Some(d) = saved.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::remove_file(&saved);
    let _ = std::fs::remove_file(title_file(j));
    let started = std::time::SystemTime::now() - Duration::from_secs(5);
    j.prog.set_stage(Some("Starting..."));
    // Also cancelled from here, as soon as a video that wasn't marked live says it is.
    let stop = cancel.child_token();
    let lines = Lines {
        live: (!j.spec.live).then(|| stop.clone()),
        ..Default::default()
    };
    let mut out = match &j.tools.backend {
        Some(b) => download_with(b.clone(), j, args, &stop, lines).await,
        None => download_process(j, &args, &stop, lines).await,
    };
    if stop.is_cancelled() && !cancel.is_cancelled() && !matches!(out, Ok(Some(_))) {
        return Ok(Fetched::Live);
    }
    // yt-dlp finished without telling us the file: read the file it wrote, then look in the folder.
    if let Ok(Some(None)) = out {
        let stem = j
            .file_name
            .rsplit_once('.')
            .map_or(&*j.file_name, |(s, _)| s);
        let dir = if j.spec.live {
            work_dir(&j.dir, &j.file_name)
        } else {
            j.dir.clone()
        };
        let named = read_saved_file(&saved)
            .filter(|p| Path::new(p).is_file())
            .or_else(|| find_saved(&dir, stem, started));
        out = Ok(Some(named));
    }
    let _ = std::fs::remove_file(&saved);
    out.map(|o| o.map_or(Fetched::Stopped, Fetched::File))
}

/// How one run of the download command ended.
enum Fetched {
    /// Cancelled.
    Stopped,
    /// A download not marked live turned out to be: it was stopped at once.
    Live,
    /// Finished, with the file's path when it could be found.
    File(Option<String>),
}

/// What yt-dlp's output lines have told us so far.
#[derive(Default)]
struct Lines {
    file: Option<String>,
    base: u64,
    last: u64,
    /// Cancelled when yt-dlp says the video is live, for a download that didn't know.
    live: Option<CancellationToken>,
}

impl Lines {
    fn read(&mut self, l: &str, prog: &Progress) {
        if let Some(p) = parse_progress(l) {
            if p.downloaded + 1_000_000 < self.last {
                self.base += self.last; // the next file (audio after video) started
            }
            self.last = p.downloaded;
            prog.bytes.store(self.base + p.downloaded, Relaxed);
            if let Some(t) = p.total {
                prog.est.store(self.base + t, Relaxed);
            }
            prog.set_stage(None);
        } else if let Some(f) = l.strip_prefix("BUDDYFILE ") {
            self.file = Some(f.trim().to_string());
        } else if l.trim() == "BUDDYLIVE True" {
            if let Some(stop) = &self.live {
                stop.cancel();
            }
        }
    }
}

/// Outer None: cancelled. Inner None: yt-dlp never named the file.
type Saved = Option<Option<String>>;

async fn download_with(
    b: Arc<dyn MediaBackend>,
    j: &MediaJob,
    args: Vec<String>,
    cancel: &CancellationToken,
    lines: Lines,
) -> Result<Saved> {
    let pid = j.id.to_string();
    let lines = Arc::new(Mutex::new(lines));
    let (l, prog, run_b, run_pid) = (lines.clone(), j.prog.clone(), b.clone(), pid.clone());
    let mut run = tokio::task::spawn_blocking(move || {
        let on_line = move |line: &str| l.lock().unwrap().read(line, &prog);
        run_b.download(&run_pid, args, Box::new(on_line))
    });
    let exit = tokio::select! {
        r = &mut run => r.map_err(|e| BuddyError::Other(e.to_string()))?,
        _ = cancel.cancelled() => {
            // Ask again until it ends: a cancel that arrives before the run has started is lost.
            loop {
                b.cancel(&pid);
                if tokio::time::timeout(Duration::from_millis(500), &mut run).await.is_ok() {
                    return Ok(None);
                }
            }
        }
    };
    if exit.exit_code != 0 {
        return Err(map_error(&exit.stderr_tail));
    }
    let file = lines.lock().unwrap().file.take();
    Ok(Some(file))
}

async fn download_process(
    j: &MediaJob,
    args: &[String],
    cancel: &CancellationToken,
    mut lines: Lines,
) -> Result<Saved> {
    let mut child = proc::command(&j.tools.ytdlp)
        .args(args)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| BuddyError::Io(format!("couldn't start yt-dlp: {e}")))?;
    let pid = child.id();
    // Read bytes, not text: a title with a character the console can't write as UTF-8 would
    // otherwise end the reading, and the file name at the very end would be lost.
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut err = BufReader::new(child.stderr.take().unwrap());
    let (mut out_buf, mut err_buf) = (Vec::<u8>::new(), Vec::<u8>::new());
    let mut tail = Vec::<String>::new();
    let (mut out_open, mut err_open) = (true, true);
    let text = |b: &mut Vec<u8>| {
        let t = String::from_utf8_lossy(b).trim_end().to_string();
        b.clear();
        t
    };
    while out_open || err_open {
        tokio::select! {
            _ = cancel.cancelled() => {
                proc::kill_tree(pid).await;
                let _ = child.wait().await;
                return Ok(None);
            }
            n = out.read_until(b'\n', &mut out_buf), if out_open => match n {
                Ok(n) if n > 0 => { let l = text(&mut out_buf); lines.read(&l, &j.prog) }
                _ => out_open = false,
            },
            n = err.read_until(b'\n', &mut err_buf), if err_open => match n {
                Ok(n) if n > 0 => { let l = text(&mut err_buf); tail.push(l); if tail.len() > 30 { tail.remove(0); } }
                _ => err_open = false,
            },
        }
    }
    let status = child.wait().await?;
    if !status.success() {
        return Err(map_error(&tail.join("\n")));
    }
    Ok(Some(lines.file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn video_info() {
        let v = json!({"id":"x1","title":"A video","uploader":"Me","duration":93.5,"thumbnail":"http://t/1.jpg",
            "subtitles":{"en":[{}],"live_chat":[{}]},
            "formats":[
              {"format_id":"sb0","ext":"mhtml","height":90},
              {"format_id":"140","ext":"m4a","vcodec":"none","acodec":"mp4a","tbr":130.0,"filesize":1000},
              {"format_id":"137","ext":"mp4","height":1080,"vcodec":"avc1","acodec":"none","filesize_approx":50000000.0},
              {"format_id":"22","ext":"mp4","height":720,"vcodec":"avc1","acodec":"mp4a"}]});
        let Parsed::Media(m) = parse_info(&v, "https://site/watch?v=x1&list=PL1").unwrap() else {
            panic!()
        };
        assert_eq!(m.title, "A video");
        assert_eq!(m.heights, vec![1080, 720]);
        assert!(m.has_audio);
        assert_eq!(m.subtitles, vec!["en"]);
        assert_eq!(m.formats.len(), 3);
        assert!(m.playlist_url.is_some());
        assert!(!m.drm);
    }

    #[test]
    fn all_drm_formats_mean_protected() {
        let v =
            json!({"id":"x","title":"t","formats":[{"format_id":"1","ext":"mp4","has_drm":true}]});
        let Parsed::Media(m) = parse_info(&v, "https://s/x").unwrap() else {
            panic!()
        };
        assert!(m.drm);
    }

    #[test]
    fn playlist_info() {
        let v = json!({"_type":"playlist","title":"Mix","entries":[{"id":"a","url":"https://s/a","title":"One","duration":10},{"id":"b","url":"https://s/b"}]});
        let Parsed::Playlist(p) = parse_info(&v, "https://s/list").unwrap() else {
            panic!()
        };
        assert_eq!(p.entries.len(), 2);
        assert_eq!(p.entries[1].title, "https://s/b");
    }

    #[test]
    fn finds_the_saved_file_without_its_name_on_stdout() {
        let d = tempfile::tempdir().unwrap();
        let before = std::time::SystemTime::now() - Duration::from_secs(5);
        std::fs::write(d.path().join("Old.mp4"), b"x").unwrap();
        std::fs::write(d.path().join("Clip \u{1F680} 16K.mp4.part"), b"x").unwrap();
        std::fs::write(d.path().join("Clip \u{1F680} 16K.mp4"), b"data").unwrap();
        std::fs::write(d.path().join("Clip \u{1F680} 16K.en.vtt"), b"x").unwrap();
        // The file yt-dlp wrote is read as UTF-8 whatever the console used.
        let list = d.path().join("saved");
        std::fs::write(&list, "\u{feff}C:/x/Clip \u{1F680} 16K.mp4\n\n").unwrap();
        assert_eq!(
            read_saved_file(&list).as_deref(),
            Some("C:/x/Clip \u{1F680} 16K.mp4")
        );
        let found = find_saved(d.path(), "Clip \u{1F680} 16K", before).unwrap();
        assert!(found.ends_with("Clip \u{1F680} 16K.mp4"), "{found}");
        // Nothing new since the run began: nothing is guessed.
        let later = std::time::SystemTime::now() + Duration::from_secs(60);
        assert!(find_saved(d.path(), "Clip", later).is_none());
    }

    #[test]
    fn progress_lines() {
        assert_eq!(
            parse_progress("BUDDY 500 1000 NA"),
            Some(Prog {
                downloaded: 500,
                total: Some(1000)
            })
        );
        assert_eq!(
            parse_progress("BUDDY 500 NA 2000"),
            Some(Prog {
                downloaded: 500,
                total: Some(2000)
            })
        );
        assert_eq!(
            parse_progress("BUDDY 500 NA NA"),
            Some(Prog {
                downloaded: 500,
                total: None
            })
        );
        assert_eq!(parse_progress("[download] 5%"), None);
        assert_eq!(parse_progress("BUDDY NA NA NA"), None);
    }

    #[test]
    fn errors_are_mapped() {
        assert_eq!(
            map_error("ERROR: Unsupported URL: https://x").code(),
            "E_UNSUPPORTED"
        );
        assert_eq!(
            map_error("ERROR: [youtube] abc: Sign in to confirm you’re not a bot").code(),
            "E_SIGN_IN"
        );
        assert_eq!(
            map_error("ERROR: This video is DRM protected").code(),
            "E_DRM"
        );
        assert_eq!(
            map_error("ERROR: HTTP Error 429: Too Many Requests").code(),
            "E_HTTP_429"
        );
        assert_eq!(
            map_error("ERROR: Something odd happened").message(),
            "Something odd happened"
        );
    }

    /// A yt-dlp whose quick way fails with `refusal`; it notes which way each run went.
    struct Picky {
        refusal: &'static str,
        ran: Mutex<Vec<bool>>,
    }

    impl Picky {
        fn new(refusal: &'static str) -> Arc<Picky> {
            Arc::new(Picky {
                refusal,
                ran: Default::default(),
            })
        }

        fn quick(&self, args: &[String]) -> bool {
            let end = args.iter().position(|a| a == "--").unwrap();
            let quick = args[..end].windows(2).any(|w| w == QUICK);
            self.ran.lock().unwrap().push(quick);
            quick
        }

        fn ran(&self) -> Vec<bool> {
            std::mem::take(&mut self.ran.lock().unwrap())
        }
    }

    impl MediaBackend for Picky {
        fn info(&self, _: &str, args: Vec<String>) -> std::result::Result<String, String> {
            if self.quick(&args) {
                Err(self.refusal.into())
            } else {
                Ok(r#"{"id":"1","title":"Found","formats":[]}"#.into())
            }
        }
        fn download(
            &self,
            _: &str,
            _: Vec<String>,
            _: Box<dyn Fn(&str) + Send + Sync>,
        ) -> super::super::MediaExit {
            unreachable!("these tests only look up")
        }
        fn cancel(&self, _: &str) {}
    }

    fn picky_tools(b: &Arc<Picky>) -> Tools {
        let b: Arc<dyn MediaBackend> = b.clone();
        Tools::find(None, Some(&b)).unwrap()
    }

    const YOUTUBE: &str = "https://www.youtube.com/watch?v=jNQXAC9IVRw";

    #[tokio::test]
    async fn a_youtube_lookup_tries_the_way_without_javascript_first() {
        let b = Picky::new("ERROR: [youtube] jNQXAC9IVRw: This video is unavailable");
        let tools = picky_tools(&b);
        let found = info(&tools, YOUTUBE, None, &[], false, None).await.unwrap();
        assert!(matches!(found, Parsed::Media(m) if m.title == "Found"));
        assert_eq!(b.ran(), [true, false]);
        // Cookies and playlists go the normal way at once.
        let cookies = Path::new("cookies.txt");
        info(&tools, YOUTUBE, Some(cookies), &[], false, None)
            .await
            .unwrap();
        info(&tools, YOUTUBE, None, &[], true, None).await.unwrap();
        assert_eq!(b.ran(), [false, false]);
        // Another video site isn't asked twice; a page that could hold a YouTube video is.
        let other = info(&tools, "https://vimeo.com/1", None, &[], false, None).await;
        assert!(other.is_err());
        assert_eq!(b.ran(), [true]);
        for page in [
            "https://blog.example/post",
            "https://www.reddit.com/r/videos/comments/abc/a_title/",
            "https://x.com/nasa/status/12345",
        ] {
            info(&tools, page, None, &[], false, None).await.unwrap();
            assert_eq!(b.ran(), [true, false], "{page}");
        }
    }

    #[tokio::test]
    async fn a_network_failure_is_not_tried_another_way() {
        let b = Picky::new("ERROR: unable to download webpage: The read operation timed out");
        let tools = picky_tools(&b);
        let e = info(&tools, YOUTUBE, None, &[], false, None).await;
        assert_eq!(e, Err(BuddyError::Timeout));
        assert_eq!(b.ran(), [true]);
    }

    #[test]
    fn download_command_is_a_list_with_the_link_last() {
        let job = MediaJob {
            id: DownloadId::new_v4(),
            url: "https://site/watch?v=1; rm -rf /".into(),
            spec: MediaSpec {
                preset: Preset::P720,
                subs: true,
                ..Default::default()
            },
            dir: "C:/d".into(),
            file_name: "My video.mp4".into(),
            headers: vec![("Referer".into(), "https://site/".into())],
            tools: Tools {
                ytdlp: "yt-dlp".into(),
                ffmpeg: Some("ffmpeg".into()),
                deno: None,
                backend: None,
            },
            data_dir: None,
            rate: Some(1000),
            connections: 8,
            prog: Default::default(),
            ffmpeg: None,
            ffmpeg_env: vec![],
            finish: Default::default(),
        };
        let a = download_args(&job, None);
        let n = a.len();
        assert_eq!(a[n - 2], "--");
        assert_eq!(a[n - 1], "https://site/watch?v=1; rm -rf /");
        assert!(a.contains(&Preset::P720.selector()));
        assert!(a
            .windows(2)
            .any(|w| w == ["-S", "res:720,vcodec:h264,acodec:aac"]));
        assert!(a.contains(&"My video.%(ext)s".to_string()));
        assert!(a.contains(&"--embed-subs".to_string()));
        assert!(a.contains(&"--referer".to_string()));
        assert!(a.windows(2).any(|w| w == ["--concurrent-fragments", "8"]));
        // Asked to say whether it is live, and (added without a title) what it is called.
        assert!(a
            .windows(2)
            .any(|w| w == ["--print", "before_dl:BUDDYLIVE %(is_live)s"]));
        assert!(a
            .windows(2)
            .any(|w| w == ["--print-to-file", "before_dl:%(title)j"]));

        let mut job = job;
        job.spec.format_id = Some("396".into());
        let picked = download_args(&job, None);
        assert!(picked.contains(&"396+ba[audio_channels<=?2]/396+ba/396".to_string()));
        assert!(picked.windows(2).any(|w| w == ["-S", "acodec:aac"])); // the exact format they chose

        job.spec.format_id = None;
        job.spec.live = true;
        job.spec.title = Some("My video".into());
        let a = download_args(&job, None);
        assert!(a.contains(&crate::media::presets::Preset::P720.live_selector()));
        assert!(a.windows(2).any(|w| w == ["--downloader", "m3u8:ffmpeg"]));
        assert!(a.contains(&"rec.%(ext)s".to_string()));
        assert!(!a
            .iter()
            .any(|x| x == "--embed-subs" || x == "--merge-output-format"));
        assert!(!a.iter().any(|x| x.starts_with("before_dl:")));
    }

    /// Stands in for yt-dlp.exe at a lookup: `waiting` runs when a link arrives on its input,
    /// `direct` when there is none (the normal run).
    fn lookup_program(dir: &Path, name: &str, waiting: &str, direct: &str) -> Tools {
        #[cfg(windows)]
        let (path, script) = (
            dir.join(format!("{name}.cmd")),
            [
                "@echo off",
                "set url=",
                "set /p url=",
                "if defined url goto waiting",
                direct,
                "exit /b 0",
                ":waiting",
                waiting,
            ]
            .join("\r\n"),
        );
        #[cfg(unix)]
        let (path, script) = (
            dir.join(format!("{name}.sh")),
            format!("#!/bin/sh\nurl=\nread url\nif [ -n \"$url\" ]; then\n{waiting}\nelse\n{direct}\nfi\n"),
        );
        std::fs::write(&path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Tools {
            ytdlp: path,
            ffmpeg: None,
            deno: None,
            backend: None,
        }
    }

    /// A line of a fake script that prints the answer for a video with this title.
    fn answer(title: &str) -> String {
        let json = format!(r#"{{"id":"1","title":"{title}","formats":[]}}"#);
        if cfg!(windows) {
            format!("echo {json}")
        } else {
            format!("echo '{json}'")
        }
    }

    async fn title_of(
        tools: &Tools,
        warm: &Warm,
        url: &str,
        cookies: Option<&Path>,
    ) -> Result<String> {
        match info(tools, url, cookies, &[], false, Some(warm)).await? {
            Parsed::Media(m) => Ok(m.title),
            Parsed::Playlist(p) => Ok(p.title),
        }
    }

    #[tokio::test]
    async fn a_lookup_uses_the_waiting_program_when_it_can() {
        let d = tempfile::tempdir().unwrap();
        let tools = lookup_program(d.path(), "ok", &answer("waiting"), &answer("direct"));
        let warm = Warm::default();
        let url = "https://www.youtube.com/watch?v=a&t=1";
        let title = title_of(&tools, &warm, url, None).await;
        assert_eq!(title.unwrap(), "direct", "none was started");
        prepare(&tools, &warm);
        // Another one is started for the next lookup, and so on.
        for _ in 0..2 {
            let title = title_of(&tools, &warm, url, None).await;
            assert_eq!(title.unwrap(), "waiting");
        }
        // A cookie file, or a link that can't go on one line as it is: the normal way.
        let cookies = d.path().join("c.txt");
        let title = title_of(&tools, &warm, url, Some(&cookies)).await;
        assert_eq!(title.unwrap(), "direct");
        let title = title_of(&tools, &warm, "https://h/a b", None).await;
        assert_eq!(title.unwrap(), "direct");
        warm.close().await;

        // What it says about the link counts: the program isn't run a second time.
        let tools = lookup_program(
            d.path(),
            "no",
            if cfg!(windows) {
                "echo ERROR: Unsupported URL 1>&2\r\nexit /b 1"
            } else {
                "echo 'ERROR: Unsupported URL' >&2; exit 1"
            },
            &answer("direct"),
        );
        let warm = Warm::default();
        prepare(&tools, &warm);
        let got = title_of(&tools, &warm, url, None).await;
        assert_eq!(got.unwrap_err().code(), "E_UNSUPPORTED");
        warm.close().await;

        // One that breaks without a word about the link is passed over.
        let broken = if cfg!(windows) { "exit /b 3" } else { "exit 3" };
        let tools = lookup_program(d.path(), "broken", broken, &answer("direct"));
        let warm = Warm::default();
        prepare(&tools, &warm);
        let title = title_of(&tools, &warm, url, None).await;
        assert_eq!(title.unwrap(), "direct");
        warm.close().await;
    }

    #[test]
    fn only_this_names_half_written_files_are_its_partials() {
        for name in [
            "Show.mp4.part",
            "Show.mp4.ytdl",
            "Show.f137.mp4.part",
            "Show.fhls-1080p.mp4.part-Frag3",
            "Show.f1.mp4.part-Frag3.part",
        ] {
            assert!(partial_of(name, "Show"), "{name}");
        }
        for name in [
            "Show.mp4",
            "Show.en.vtt",
            "Show.2024.mp4.part",
            "Show.final.mp4.part",
            "Show.2.f137.mp4.part",
            "Shows.mp4.part",
        ] {
            assert!(!partial_of(name, "Show"), "{name}");
        }
    }

    /// A download that was added without a title, with nothing to run it.
    fn unnamed_job(dir: &Path) -> MediaJob {
        MediaJob {
            id: DownloadId::new_v4(),
            url: "https://site/v".into(),
            spec: MediaSpec::default(),
            dir: dir.into(),
            file_name: "video.mp4".into(),
            headers: vec![],
            tools: Tools {
                ytdlp: "no-such-program-anywhere".into(),
                ffmpeg: Some("ffmpeg".into()),
                deno: None,
                backend: None,
            },
            data_dir: Some(dir.join("data")),
            rate: None,
            connections: 1,
            prog: Default::default(),
            ffmpeg: None,
            ffmpeg_env: vec![],
            finish: Default::default(),
        }
    }

    #[test]
    fn the_real_title_is_one_line_and_writes_over_no_subtitles() {
        let d = tempfile::tempdir().unwrap();
        let job = unnamed_job(d.path());
        let since = std::time::SystemTime::now() - Duration::from_secs(5);
        std::fs::create_dir_all(d.path().join("data/tmp")).unwrap();
        // What `--print-to-file before_dl:%(title)j` writes, for each video of a post.
        std::fs::write(
            title_file(&job),
            "\"Two\\nlines \\u00e9 \\ud83d\\ude00\"\r\n\"The second video\"\r\n",
        )
        .unwrap();
        for (name, text) in [
            ("video.mp4", "picture"),
            ("video.en.vtt", "new"),
            ("video.de.vtt", "neu"),
            ("Two lines \u{e9} \u{1F600}.en.vtt", "kept"),
        ] {
            std::fs::write(d.path().join(name), text).unwrap();
        }
        let name = retitle(&job, "video.mp4".into(), since);
        assert_eq!(name, "Two lines \u{e9} \u{1F600}.mp4");
        let read = |n: &str| std::fs::read_to_string(d.path().join(n)).unwrap();
        assert_eq!(read("Two lines \u{e9} \u{1F600}.en.vtt"), "kept");
        assert_eq!(read("Two lines \u{e9} \u{1F600}.de.vtt"), "neu");
        assert_eq!(read("video.en.vtt"), "new");
    }

    #[tokio::test]
    async fn its_own_recording_left_by_a_crash_is_saved_though_not_marked_live() {
        let d = tempfile::tempdir().unwrap();
        let job = unnamed_job(d.path());
        let work = work_dir(d.path(), "video.mp4");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("rec.mp4.part"), b"from before").unwrap();
        std::fs::write(work.join(format!("{}.live", job.id)), b"").unwrap();
        let out = run_download(job, CancellationToken::new()).await;
        let Outcome::Completed {
            file_name, size, ..
        } = out
        else {
            panic!("not saved")
        };
        assert_eq!((file_name.as_str(), size), ("video.ts", 11));
        assert!(!work.exists());
    }

    /// Stands in for yt-dlp.exe: says the video is live and hangs, leaving a half-written file.
    /// Run again, it "records" until it is stopped.
    fn live_program(dir: &Path) -> PathBuf {
        #[cfg(windows)]
        {
            let p = dir.join("fake.cmd");
            let script = [
                "@echo off",
                "if exist \"%~dp0ran\" goto again",
                "type nul > \"%~dp0ran\"",
                "<nul set /p=half> \"%~dp0Show.f1.mp4.part\"",
                "echo BUDDYLIVE True",
                "ping -n 30 127.0.0.1 >nul",
                "exit /b 1",
                ":again",
                "<nul set /p=recorded> \"%~dp0Show.mp4.buddyparts\\rec.mp4.part\"",
                "ping -n 30 127.0.0.1 >nul",
            ];
            std::fs::write(&p, script.join("\r\n")).unwrap();
            p
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let p = dir.join("fake.sh");
            let script = [
                "#!/bin/sh",
                "d=\"$(dirname \"$0\")\"",
                "if [ -e \"$d/ran\" ]; then",
                "  printf recorded > \"$d/Show.mp4.buddyparts/rec.mp4.part\"",
                "else",
                "  : > \"$d/ran\"",
                "  printf half > \"$d/Show.f1.mp4.part\"",
                "  echo 'BUDDYLIVE True'",
                "fi",
                "sleep 30",
            ];
            std::fs::write(&p, script.join("\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        }
    }

    #[tokio::test]
    async fn a_program_run_that_turns_out_live_is_recorded_instead() {
        let d = tempfile::tempdir().unwrap();
        let job = MediaJob {
            id: DownloadId::new_v4(),
            url: "https://site/live".into(),
            spec: MediaSpec {
                title: Some("Show".into()),
                ..Default::default()
            },
            dir: d.path().into(),
            file_name: "Show.mp4".into(),
            headers: vec![],
            tools: Tools {
                ytdlp: live_program(d.path()),
                ffmpeg: Some("ffmpeg".into()),
                deno: None,
                backend: None,
            },
            data_dir: Some(d.path().join("data")),
            rate: None,
            connections: 1,
            prog: Default::default(),
            ffmpeg: None, // so the recording is kept as it is
            ffmpeg_env: vec![],
            finish: Default::default(),
        };
        let (prog, finish) = (job.prog.clone(), job.finish.clone());
        let run = tokio::spawn(run_download(job, CancellationToken::new()));
        let work = work_dir(d.path(), "Show.mp4");
        tokio::time::timeout(Duration::from_secs(20), async {
            while !(prog.live.load(Relaxed) && recording(&work).is_some_and(|r| r.1 == 8)) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("never recorded");
        assert!(!d.path().join("Show.f1.mp4.part").exists());
        finish.cancel(); // "Stop recording"
        let out = tokio::time::timeout(Duration::from_secs(20), run)
            .await
            .unwrap()
            .unwrap();
        let Outcome::Completed {
            file_name, size, ..
        } = out
        else {
            panic!("not saved")
        };
        assert_eq!((file_name.as_str(), size), ("Show.ts", 8));
    }
}

#[cfg(test)]
mod quality_tests {
    use super::*;
    use serde_json::json;

    /// The shape of a real YouTube answer (trimmed): several codecs per height, a 5.1 sound
    /// track, a format with no codecs, and a "premium" 1080p with no size.
    fn youtube() -> Value {
        json!({"id":"aqz","title":"Big Buck Bunny","duration":635.0,"formats":[
          {"format_id":"139","ext":"m4a","vcodec":"none","acodec":"mp4a.40.5","tbr":48.8,"filesize":3871021,"audio_channels":2},
          {"format_id":"251","ext":"webm","vcodec":"none","acodec":"opus","tbr":128.7,"filesize":10206682,"audio_channels":2},
          {"format_id":"140","ext":"m4a","vcodec":"none","acodec":"mp4a.40.2","tbr":129.5,"filesize":10271496,"audio_channels":2},
          {"format_id":"258","ext":"m4a","vcodec":"none","acodec":"mp4a.40.2","tbr":387.9,"filesize":30767611,"audio_channels":6},
          {"format_id":"773","ext":"m4a","vcodec":"","acodec":"","tbr":336.7,"filesize":26687260},
          {"format_id":"160","ext":"mp4","height":144,"fps":30,"vcodec":"avc1.4d400c","acodec":"none","tbr":57.2,"filesize":4541422},
          {"format_id":"136","ext":"mp4","height":720,"fps":30,"vcodec":"avc1.4d401f","acodec":"none","tbr":1195.4,"filesize":94822632},
          {"format_id":"298","ext":"mp4","height":720,"fps":60,"vcodec":"avc1.64002a","acodec":"none","tbr":2016.9,"filesize":159981757},
          {"format_id":"299","ext":"mp4","height":1080,"fps":60,"vcodec":"avc1.64002a","acodec":"none","tbr":3557.8,"filesize":282209171},
          {"format_id":"312","ext":"mp4","height":1080,"fps":60,"vcodec":"avc1.640032","acodec":"none","tbr":7206.1},
          {"format_id":"399","ext":"mp4","height":1080,"fps":60,"vcodec":"av01.0.12M.08","acodec":"none","tbr":1713.4,"filesize":135906768},
          {"format_id":"315","ext":"webm","height":2160,"fps":60,"vcodec":"vp9","acodec":"none","tbr":18517.9,"filesize":1468852876},
          {"format_id":"401","ext":"mp4","height":2160,"fps":60,"vcodec":"av01.0.13M.08","acodec":"none","tbr":8844.4,"filesize":701544095},
          {"format_id":"sb0","ext":"mhtml","height":90,"vcodec":"none","acodec":"none"}
        ]})
    }

    fn media(v: &Value) -> MediaInfo {
        match parse_info(v, "https://www.youtube.com/watch?v=aqz").unwrap() {
            Parsed::Media(m) => m,
            _ => panic!("not a video"),
        }
    }

    #[test]
    fn youtube_lists_every_resolution_with_the_size_that_will_be_downloaded() {
        let m = media(&youtube());
        let got: Vec<(Preset, Option<u32>)> =
            m.qualities.iter().map(|q| (q.preset, q.height)).collect();
        assert_eq!(
            got,
            vec![
                (Preset::Best, Some(2160)),
                (Preset::P1080, Some(1080)),
                (Preset::P720, Some(720)),
                (Preset::P144, Some(144)),
                (Preset::AudioM4a, None),
                (Preset::AudioMp3, None),
            ]
        );
        let size = |i: usize| m.qualities[i].size;
        let sound = 10_271_496; // the stereo AAC track, not the 5.1 one
        assert_eq!(size(0), Some(1_468_852_876 + sound)); // no H.264 at 4K: VP9 (yt-dlp ranks it above AV1)
        assert_eq!(size(1), Some(282_209_171 + sound)); // H.264, not the premium one with no size
        assert_eq!(size(2), Some(159_981_757 + sound)); // the 60 fps one
        assert_eq!(size(3), Some(4_541_422 + sound));
        assert_eq!(size(4), Some(sound)); // M4A is the YouTube track itself
        assert_eq!(size(5), Some(19_050_000)); // MP3: about 240 kbit/s for 635 s
    }

    #[test]
    fn a_wide_film_is_listed_under_its_nominal_step() {
        let v = json!({"id":"w","title":"Wide","duration":100.0,"formats":[
          {"format_id":"a","ext":"mp4","height":804,"vcodec":"avc1","acodec":"none","filesize":1000},
          {"format_id":"b","ext":"mp4","height":536,"vcodec":"avc1","acodec":"none","filesize":500}]});
        let m = media(&v);
        let steps: Vec<_> = m.qualities.iter().map(|q| q.height).collect();
        assert_eq!(steps, vec![Some(1080), Some(720)]);
        assert_eq!(m.qualities[1].preset, Preset::P720);
        // No sound anywhere: no audio choices.
        assert!(m.qualities.iter().all(|q| !q.preset.is_audio()));
    }

    #[test]
    fn size_is_worked_out_from_the_bitrate_when_the_site_gives_none() {
        let v = json!({"id":"s","title":"S","duration":100.0,"formats":[
          {"format_id":"a","ext":"mp4","vcodec":"none","acodec":"mp4a","tbr":128.0},
          {"format_id":"v","ext":"mp4","height":720,"vcodec":"avc1","acodec":"none","tbr":800.0}]});
        let m = media(&v);
        // (800 + 128) kbit/s for 100 s
        assert_eq!(
            m.qualities[0].size,
            Some((800_000.0 / 8.0 * 100.0) as u64 + (128_000.0 / 8.0 * 100.0) as u64)
        );
    }

    #[test]
    fn a_picture_of_unknown_height_is_still_offered_as_best() {
        let v = json!({"id":"u","title":"U","duration":10.0,"formats":[
          {"format_id":"0","ext":"mp4","vcodec":"avc1","acodec":"mp4a"}]});
        let m = media(&v);
        assert_eq!(m.qualities[0].preset, Preset::Best);
        assert_eq!(m.qualities[0].height, None);
    }

    #[test]
    fn audio_only_pages_list_just_the_audio_choices() {
        let v = json!({"id":"m","title":"Song","duration":200.0,"formats":[
          {"format_id":"251","ext":"webm","vcodec":"none","acodec":"opus","tbr":128.0,"filesize":3_000_000}]});
        let m = media(&v);
        let got: Vec<_> = m.qualities.iter().map(|q| (q.preset, q.size)).collect();
        // Opus only: the M4A has to be made, so its size is unknown; the MP3 is about 240 kbit/s.
        assert_eq!(
            got,
            vec![
                (Preset::AudioM4a, None),
                (Preset::AudioMp3, Some(6_000_000))
            ]
        );
    }

    fn job(preset: Preset, container: &str) -> MediaJob {
        MediaJob {
            id: DownloadId::new_v4(),
            url: "https://www.youtube.com/watch?v=aqz".into(),
            spec: MediaSpec {
                preset,
                container: container.into(),
                ..Default::default()
            },
            dir: "/d".into(),
            file_name: "Big Buck Bunny.mp4".into(),
            headers: vec![],
            tools: Tools {
                ytdlp: "yt-dlp".into(),
                ffmpeg: Some("ffmpeg".into()),
                deno: Some("deno".into()),
                backend: None,
            },
            data_dir: None,
            rate: None,
            connections: 8,
            prog: Default::default(),
            ffmpeg: None,
            ffmpeg_env: vec![],
            finish: Default::default(),
        }
    }

    #[test]
    fn video_downloads_rank_by_height_then_compatibility() {
        for preset in [
            Preset::Best,
            Preset::P2160,
            Preset::P1440,
            Preset::P360,
            Preset::P144,
        ] {
            let a = download_args(&job(preset, "mp4"), None);
            let sort = preset.sort().unwrap();
            assert!(
                a.windows(2).any(|w| w == ["-S", sort.as_str()]),
                "{preset:?}"
            );
            assert!(
                a.windows(2)
                    .any(|w| w == ["-f", preset.selector().as_str()]),
                "{preset:?}"
            );
            assert!(a.windows(2).any(|w| w == ["--merge-output-format", "mp4"]));
            assert!(!a.contains(&"-x".to_string()));
        }
        let a = download_args(&job(Preset::P1080, "mkv"), None);
        assert!(a.windows(2).any(|w| w == ["--merge-output-format", "mkv"]));
    }

    #[test]
    fn audio_downloads_are_converted_and_never_sorted_by_picture() {
        for (preset, fmt) in [(Preset::AudioMp3, "mp3"), (Preset::AudioM4a, "m4a")] {
            let a = download_args(&job(preset, "mp4"), None);
            assert!(a.contains(&"-x".to_string()));
            assert!(a.windows(2).any(|w| w == ["--audio-format", fmt]));
            assert!(a.windows(2).any(|w| w == ["--audio-quality", "0"]));
            assert!(!a.contains(&"-S".to_string()));
            assert!(!a.contains(&"--merge-output-format".to_string()));
        }
    }

    #[test]
    fn a_vertical_video_is_listed_by_its_shorter_side() {
        // A YouTube Short: 1080x1920 is "1080p", not "2160p".
        let v = json!({"id":"sh","title":"Short","duration":16.0,"formats":[
          {"format_id":"136","ext":"mp4","width":720,"height":1280,"vcodec":"avc1","acodec":"none","filesize":1200},
          {"format_id":"779","ext":"webm","width":608,"height":1080,"vcodec":"vp9","acodec":"none","filesize":900},
          {"format_id":"137","ext":"mp4","width":1080,"height":1920,"vcodec":"avc1","acodec":"none","filesize":2000},
          {"format_id":"134","ext":"mp4","width":360,"height":640,"vcodec":"avc1","acodec":"none","filesize":400}]});
        let m = media(&v);
        let got: Vec<_> = m
            .qualities
            .iter()
            .map(|q| (q.preset, q.height, q.size))
            .collect();
        assert_eq!(
            got,
            vec![
                (Preset::Best, Some(1080), Some(2000)),
                (Preset::P720, Some(720), Some(1200)),
                (Preset::P360, Some(360), Some(400)),
            ]
        );
        assert_eq!(m.heights, vec![1080, 720, 608, 360]);
    }

    #[test]
    fn formats_that_name_no_codec_still_count_as_video() {
        // Common outside YouTube: the progressive files say nothing, only the sound track does.
        let v = json!({"id":"x","title":"X","duration":10.0,"formats":[
          {"format_id":"a","ext":"m4a","vcodec":"none","acodec":"mp4a","filesize":100},
          {"format_id":"sd","ext":"mp4","height":360,"filesize":1000},
          {"format_id":"hd","ext":"mp4","height":720,"filesize":2000}]});
        let m = media(&v);
        let got: Vec<_> = m.qualities.iter().map(|q| (q.preset, q.height)).collect();
        assert_eq!(
            got,
            vec![
                (Preset::Best, Some(720)),
                (Preset::P360, Some(360)),
                (Preset::AudioM4a, None),
                (Preset::AudioMp3, None),
            ]
        );
    }
}
