//! yt-dlp: ask what a page offers, and download it. Arguments always go as a list (never through a
//! shell) and the link comes after `--`, so a link can't be mistaken for an option.
use super::{ffmpeg, presets::Preset, proc, MediaBackend};
use crate::error::{BuddyError, Result};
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
        formats.push(FormatInfo {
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
    let mut heights: Vec<u32> = formats.iter().filter_map(|f| f.height).collect();
    heights.sort_unstable_by(|a, b| b.cmp(a));
    heights.dedup();
    let has_audio = formats.iter().any(|f| f.acodec.is_some());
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
        duration: v.get("duration").and_then(Value::as_f64),
        thumbnail: s(v, "thumbnail"),
        live: v.get("is_live").and_then(Value::as_bool).unwrap_or(false),
        formats,
        heights,
        has_audio,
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

/// Asks yt-dlp about a link (one video, or a playlist when the link is one).
pub async fn info(
    tools: &Tools,
    url: &str,
    cookies: Option<&Path>,
    headers: &[(String, String)],
    playlist: bool,
) -> Result<Parsed> {
    let mut args = tools.common();
    args.extend(["-J".into()]);
    if playlist {
        args.push("--flat-playlist".into());
    } else {
        args.push("--no-playlist".into());
    }
    add_request_options(&mut args, cookies, headers);
    args.push("--".into());
    args.push(url.into());
    if let Some(b) = &tools.backend {
        let out = backend_info(b.clone(), args).await?;
        return parse_json(out.as_bytes(), url);
    }
    let out = tokio::time::timeout(
        Duration::from_secs(90),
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
    let r = tokio::time::timeout(Duration::from_secs(90), run)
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
    a.extend([
        "--concurrent-fragments".into(),
        j.connections.clamp(1, 16).to_string(),
    ]);
    // A picked format may be picture only, so add the best sound. yt-dlp drops the
    // extra audio when the format already has its own.
    let selector = match &j.spec.format_id {
        Some(id) if id.contains('+') => id.clone(),
        Some(id) => format!("{id}+ba/{id}"),
        None if j.spec.live => j.spec.preset.live_selector(),
        None => j.spec.preset.selector().into(),
    };
    a.extend(["-f".into(), selector]);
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

pub async fn run_download(job: MediaJob, cancel: CancellationToken) -> Outcome {
    let run = if job.spec.live {
        record(&job, &cancel).await
    } else {
        run_inner(&job, &cancel).await
    };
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

async fn run_inner(j: &MediaJob, cancel: &CancellationToken) -> Result<Option<(String, u64)>> {
    let Some(file) = fetch(j, cancel).await? else {
        return Ok(None);
    };
    let path = file.ok_or_else(|| {
        BuddyError::Other("yt-dlp finished but didn't say where it saved the file.".into())
    })?;
    let size = tokio::fs::metadata(&path).await?.len();
    let name = Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Some((name, size)))
}

/// Runs the download command once.
async fn fetch(j: &MediaJob, cancel: &CancellationToken) -> Result<Saved> {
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
    j.prog.set_stage(Some("Starting..."));
    match &j.tools.backend {
        Some(b) => download_with(b.clone(), j, args, cancel).await,
        None => download_process(j, &args, cancel).await,
    }
}

/// What yt-dlp's output lines have told us so far.
#[derive(Default)]
struct Lines {
    file: Option<String>,
    base: u64,
    last: u64,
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
) -> Result<Saved> {
    let pid = j.id.to_string();
    let lines = Arc::new(Mutex::new(Lines::default()));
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
) -> Result<Saved> {
    let mut child = proc::command(&j.tools.ytdlp)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| BuddyError::Io(format!("couldn't start yt-dlp: {e}")))?;
    let pid = child.id();
    let mut out = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut err = BufReader::new(child.stderr.take().unwrap()).lines();
    let (mut tail, mut lines) = (Vec::<String>::new(), Lines::default());
    let (mut out_open, mut err_open) = (true, true);
    while out_open || err_open {
        tokio::select! {
            _ = cancel.cancelled() => {
                proc::kill_tree(pid).await;
                let _ = child.wait().await;
                return Ok(None);
            }
            l = out.next_line(), if out_open => match l {
                Ok(Some(l)) => lines.read(&l, &j.prog),
                _ => out_open = false,
            },
            l = err.next_line(), if err_open => match l {
                Ok(Some(l)) => { tail.push(l); if tail.len() > 30 { tail.remove(0); } }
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
        assert!(a.contains(&"bv*[height<=720]+ba/b[height<=720]/b".to_string()));
        assert!(a.contains(&"My video.%(ext)s".to_string()));
        assert!(a.contains(&"--embed-subs".to_string()));
        assert!(a.contains(&"--referer".to_string()));
        assert!(a.windows(2).any(|w| w == ["--concurrent-fragments", "8"]));

        let mut job = job;
        job.spec.format_id = Some("396".into());
        assert!(download_args(&job, None).contains(&"396+ba/396".to_string()));

        job.spec.format_id = None;
        job.spec.live = true;
        let a = download_args(&job, None);
        assert!(a.contains(&crate::media::presets::Preset::P720.live_selector()));
        assert!(a.windows(2).any(|w| w == ["--downloader", "m3u8:ffmpeg"]));
        assert!(a.contains(&"rec.%(ext)s".to_string()));
        assert!(!a
            .iter()
            .any(|x| x == "--embed-subs" || x == "--merge-output-format"));
    }
}
