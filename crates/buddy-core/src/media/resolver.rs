//! Decides what a link is: a plain file, a stream, a video page or a playlist, and builds the
//! download request for the choice the user made.
use super::ytdlp::{self, MediaInfo, MediaSpec, Parsed, PlaylistInfo, Tools};
use super::MediaBackend;
use crate::error::{BuddyError, Result};
use crate::http::{self, naming};
use crate::stream::{self, Net, StreamInfo, StreamSpec};
use crate::types::{AddRequest, Kind};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Resolution {
    /// A normal file: the HTTP engine takes it.
    Direct,
    Stream(StreamInfo),
    Media(Box<MediaInfo>),
    Playlist(PlaylistInfo),
    /// DRM: refused.
    Protected,
    Unsupported,
    NeedsSignIn,
    ToolsMissing {
        tool: String,
    },
}

fn is_manifest_mime(m: &str) -> bool {
    let m = m.to_lowercase();
    m.contains("mpegurl") || m.contains("dash+xml")
}

async fn stream_resolution(
    client: &reqwest::Client,
    url: &str,
    headers: &[(String, String)],
) -> Result<Resolution> {
    let net = Net::new(client.clone(), http::header_map(headers), vec![]);
    match stream::load_manifest(&net, &http::check_url(url)?).await {
        Ok(m) => Ok(Resolution::Stream(m.info())),
        Err(e) if e.code() == "E_DRM" => Ok(Resolution::Protected),
        Err(e) => Err(e),
    }
}

pub async fn resolve(
    client: &reqwest::Client,
    data_dir: Option<&Path>,
    backend: Option<&Arc<dyn MediaBackend>>,
    url: &str,
    headers: &[(String, String)],
    playlist: bool,
) -> Result<Resolution> {
    http::check_url(url)?;
    if stream::looks_like_manifest(url) {
        return stream_resolution(client, url, headers).await;
    }
    if !playlist {
        let h = http::header_map(headers);
        let probed = tokio::time::timeout(
            std::time::Duration::from_secs(15),
            http::probe(client, url, &h),
        )
        .await;
        if let Ok(Ok(p)) = &probed {
            let mime = p.mime.clone().unwrap_or_default();
            if is_manifest_mime(&mime) {
                return stream_resolution(client, url, headers).await;
            }
            if !mime.is_empty() && !mime.contains("html") && !mime.contains("xml") {
                return Ok(Resolution::Direct);
            }
        }
    }
    let Some(tools) = Tools::find(data_dir, backend) else {
        return Ok(Resolution::ToolsMissing {
            tool: "yt-dlp".into(),
        });
    };
    // Without FFmpeg the picture and the sound can't be joined, and without Deno YouTube hides
    // most of its formats. (A media backend brings its own.)
    if tools.backend.is_none() {
        let missing = if tools.ffmpeg.is_none() {
            Some("ffmpeg")
        } else if tools.deno.is_none() && is_youtube(url) {
            Some("deno")
        } else {
            None
        };
        if let Some(tool) = missing {
            return Ok(Resolution::ToolsMissing { tool: tool.into() });
        }
    }
    let cookie = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("cookie"))
        .map(|(_, v)| v.clone());
    let host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(String::from));
    let cookie_file = match (cookie, host) {
        (Some(c), Some(h)) => Some(super::cookiefile::write(
            &data_dir
                .map(|d| d.join("tmp"))
                .unwrap_or_else(std::env::temp_dir),
            &h,
            &c,
        )?),
        _ => None,
    };
    match ytdlp::info(
        &tools,
        url,
        cookie_file.as_ref().map(|c| c.path()),
        headers,
        playlist,
    )
    .await
    {
        Ok(Parsed::Media(m)) if m.drm => Ok(Resolution::Protected),
        Ok(Parsed::Media(m)) => Ok(Resolution::Media(Box::new(m))),
        Ok(Parsed::Playlist(p)) => Ok(Resolution::Playlist(p)),
        Err(e) => match e.code().as_str() {
            "E_UNSUPPORTED" => Ok(Resolution::Unsupported),
            "E_DRM" => Ok(Resolution::Protected),
            "E_SIGN_IN" => Ok(Resolution::NeedsSignIn),
            _ => Err(e),
        },
    }
}

fn base_name(title: Option<&str>, fallback: &str) -> String {
    let t = title
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or(fallback);
    let s = naming::sanitize(t);
    s.chars().take(120).collect()
}

/// The request that starts a yt-dlp download.
pub fn media_request(
    url: &str,
    spec: MediaSpec,
    dir: Option<PathBuf>,
    headers: Vec<(String, String)>,
    source: Option<String>,
) -> AddRequest {
    let name = format!(
        "{}.{}",
        base_name(spec.title.as_deref(), "video"),
        spec.preset.ext(&spec.container)
    );
    AddRequest {
        url: url.into(),
        dir,
        file_name: Some(name),
        start: true,
        headers,
        source,
        kind: Kind::Media,
        spec: Some(serde_json::to_value(&spec).unwrap()),
        ..Default::default()
    }
}

/// The request that starts an HLS or DASH download.
pub fn stream_request(
    url: &str,
    spec: StreamSpec,
    dir: Option<PathBuf>,
    headers: Vec<(String, String)>,
    source: Option<String>,
) -> AddRequest {
    let fallback = url::Url::parse(url)
        .ok()
        .and_then(|u| {
            let segs: Vec<_> = u.path_segments()?.filter(|s| !s.is_empty()).collect();
            // .../movie/master.m3u8 -> "movie"; .../movie.m3u8 -> "movie"
            let last = segs.last()?;
            let stem = last.rsplit_once('.').map_or(*last, |(a, _)| a);
            let generic = matches!(
                stem,
                "master" | "index" | "playlist" | "manifest" | "stream"
            );
            Some(if generic && segs.len() > 1 {
                segs[segs.len() - 2].to_string()
            } else {
                stem.to_string()
            })
        })
        .unwrap_or_else(|| "video".into());
    let ext = if spec.audio_only { "m4a" } else { "mp4" };
    let name = format!("{}.{ext}", base_name(spec.title.as_deref(), &fallback));
    AddRequest {
        url: url.into(),
        dir,
        file_name: Some(name),
        start: true,
        headers,
        source,
        kind: Kind::Stream,
        spec: Some(serde_json::to_value(&spec).unwrap()),
        ..Default::default()
    }
}

/// Used by the engine when it was asked for a stream with no name chosen.
pub fn err_tools(tool: &str) -> BuddyError {
    BuddyError::Coded(
        "E_TOOLS_MISSING".into(),
        format!("{tool} isn't installed yet. Install it from the setup dialog."),
    )
}

fn is_youtube(url: &str) -> bool {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(String::from))
        .is_some_and(|h| {
            ["youtube.com", "youtu.be", "youtube-nocookie.com"]
                .iter()
                .any(|d| h == *d || h.ends_with(&format!(".{d}")))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_names_come_from_the_path() {
        let r = stream_request(
            "https://cdn/movie/master.m3u8",
            StreamSpec::default(),
            None,
            vec![],
            None,
        );
        assert_eq!(r.file_name.unwrap(), "movie.mp4");
        let r = stream_request(
            "https://cdn/clip.mpd",
            StreamSpec {
                audio_only: true,
                ..Default::default()
            },
            None,
            vec![],
            None,
        );
        assert_eq!(r.file_name.unwrap(), "clip.m4a");
        let r = stream_request(
            "https://cdn/a.m3u8",
            StreamSpec {
                title: Some("My: show?".into()),
                ..Default::default()
            },
            None,
            vec![],
            None,
        );
        assert!(r.file_name.unwrap().starts_with("My"));
    }

    #[test]
    fn media_names_follow_the_preset() {
        let r = media_request(
            "https://s/v",
            MediaSpec {
                title: Some("Song".into()),
                preset: super::super::presets::Preset::AudioMp3,
                ..Default::default()
            },
            None,
            vec![],
            None,
        );
        assert_eq!(r.file_name.unwrap(), "Song.mp3");
    }
}
