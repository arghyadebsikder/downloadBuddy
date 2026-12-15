//! yt-dlp: ask what a page offers, and download it. Arguments always go as a list (never through a
//! shell) and the link comes after `--`, so a link can't be mistaken for an option.
use super::{presets::Preset, proc};
use crate::error::{BuddyError, Result};
use crate::http::task::Outcome;
use crate::stream::{drm_error, Progress};
use crate::types::DownloadId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{atomic::Ordering::Relaxed, Arc},
};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
pub struct Tools {
    pub ytdlp: PathBuf,
    pub ffmpeg: Option<PathBuf>,
    pub deno: Option<PathBuf>,
}

impl Tools {
    pub fn find(data_dir: Option<&Path>) -> Option<Tools> {
        use super::tools::{find, Tool};
        Some(Tools {
            ytdlp: find(data_dir, Tool::YtDlp)?,
            ffmpeg: find(data_dir, Tool::Ffmpeg),
            deno: find(data_dir, Tool::Deno),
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
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(90),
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
    let v: Value = serde_json::from_slice(&out.stdout)
        .map_err(|_| BuddyError::Other("yt-dlp gave an answer we can't read.".into()))?;
    parse_info(&v, url)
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
    a.extend([
        "-f".into(),
        j.spec
            .format_id
            .clone()
            .unwrap_or_else(|| j.spec.preset.selector().into()),
    ]);
    if let Some(af) = j
        .spec
        .preset
        .audio_format()
        .filter(|_| j.spec.format_id.is_none())
    {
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
    if j.spec.subs {
        a.extend([
            "--write-subs".into(),
            "--sub-langs".into(),
            j.spec.sub_langs.clone(),
        ]);
        if j.tools.ffmpeg.is_some() && j.spec.preset.audio_format().is_none() {
            a.push("--embed-subs".into());
        }
    }
    if let Some(r) = j.rate {
        a.extend(["--limit-rate".into(), r.to_string()]);
    }
    a.extend([
        "-P".into(),
        j.dir.to_string_lossy().into_owned(),
        "-o".into(),
        if stem.is_empty() {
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
    match run_inner(&job, &cancel).await {
        Ok(Some((file_name, size))) => Outcome::Completed {
            file_name,
            size,
            checksum_actual: None,
        },
        Ok(None) => Outcome::Paused(vec![]),
        Err(e) => Outcome::Failed(e, vec![]),
    }
}

async fn run_inner(j: &MediaJob, cancel: &CancellationToken) -> Result<Option<(String, u64)>> {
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
    let mut child = proc::command(&j.tools.ytdlp)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| BuddyError::Io(format!("couldn't start yt-dlp: {e}")))?;
    let pid = child.id();
    let mut out = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut err = BufReader::new(child.stderr.take().unwrap()).lines();
    let (mut tail, mut file, mut base, mut last) =
        (Vec::<String>::new(), None::<String>, 0u64, 0u64);
    let (mut out_open, mut err_open) = (true, true);
    while out_open || err_open {
        tokio::select! {
            _ = cancel.cancelled() => {
                proc::kill_tree(pid).await;
                let _ = child.wait().await;
                return Ok(None);
            }
            l = out.next_line(), if out_open => match l {
                Ok(Some(l)) => {
                    if let Some(p) = parse_progress(&l) {
                        if p.downloaded + 1_000_000 < last { base += last; } // the next file (audio after video) started
                        last = p.downloaded;
                        j.prog.bytes.store(base + p.downloaded, Relaxed);
                        if let Some(t) = p.total { j.prog.est.store(base + t, Relaxed); }
                        j.prog.set_stage(None);
                    } else if let Some(f) = l.strip_prefix("BUDDYFILE ") {
                        file = Some(f.trim().to_string());
                    }
                }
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
            },
            data_dir: None,
            rate: Some(1000),
            connections: 8,
            prog: Default::default(),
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
    }
}
