//! Decides what a link is: a plain file, a stream, a video page or a playlist, and builds the
//! download request for the choice the user made.
use super::sites::{self, LinkClass, Site};
use super::warm::Warm;
use super::ytdlp::{self, MediaInfo, MediaSpec, Parsed, PlaylistInfo, Tools};
use super::MediaBackend;
use crate::error::{BuddyError, Result};
use crate::http::{self, naming};
use crate::stream::{self, Net, StreamInfo, StreamSpec};
use crate::types::{AddRequest, Kind};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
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

/// Asks the server what a link is: the answer when it is a file or a stream, None for a page.
async fn not_a_page(
    client: &reqwest::Client,
    url: &str,
    headers: &[(String, String)],
) -> Option<Result<Resolution>> {
    let h = http::header_map(headers);
    let probed = tokio::time::timeout(Duration::from_secs(15), http::probe(client, url, &h))
        .await
        .ok()?
        .ok()?;
    let mime = probed.mime.unwrap_or_default();
    if is_manifest_mime(&mime) {
        return Some(stream_resolution(client, url, headers).await);
    }
    (!mime.is_empty() && !mime.contains("html") && !mime.contains("xml"))
        .then_some(Ok(Resolution::Direct))
}

pub async fn resolve(
    client: &reqwest::Client,
    data_dir: Option<&Path>,
    backend: Option<&Arc<dyn MediaBackend>>,
    warm: Option<&Warm>,
    url: &str,
    headers: &[(String, String)],
    playlist: bool,
) -> Result<Resolution> {
    http::check_url(url)?;
    if stream::looks_like_manifest(url) {
        return stream_resolution(client, url, headers).await;
    }
    // A video site's page goes straight to yt-dlp. The server is only asked about such a link
    // when yt-dlp has no answer: it can still be a plain file there.
    let video_site = sites::classify(url) != LinkClass::Other;
    if !playlist && !video_site {
        if let Some(found) = not_a_page(client, url, headers).await {
            return found;
        }
    }
    let ask_after = !playlist && video_site;
    let tools = Tools::find(data_dir, backend);
    // Without FFmpeg the picture and the sound can't be joined, and without Deno YouTube hides
    // most of its formats. (A media backend brings its own.)
    let missing = match &tools {
        None => Some("yt-dlp"),
        Some(t) if t.backend.is_some() => None,
        Some(t) if t.ffmpeg.is_none() => Some("ffmpeg"),
        Some(t) if t.deno.is_none() && is_youtube(url) => Some("deno"),
        Some(_) => None,
    };
    let Some(tools) = tools.filter(|_| missing.is_none()) else {
        if ask_after {
            if let Some(found) = not_a_page(client, url, headers).await {
                return found;
            }
        }
        return Ok(Resolution::ToolsMissing {
            tool: missing.unwrap_or("yt-dlp").into(),
        });
    };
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
        warm,
    )
    .await
    {
        Ok(Parsed::Media(m)) if m.drm => Ok(Resolution::Protected),
        Ok(Parsed::Media(m)) => Ok(Resolution::Media(Box::new(m))),
        Ok(Parsed::Playlist(p)) => Ok(Resolution::Playlist(p)),
        Err(e) => match e.code().as_str() {
            "E_UNSUPPORTED" => {
                if ask_after {
                    if let Some(found) = not_a_page(client, url, headers).await {
                        return found;
                    }
                }
                Ok(Resolution::Unsupported)
            }
            "E_DRM" => Ok(Resolution::Protected),
            "E_SIGN_IN" => Ok(Resolution::NeedsSignIn),
            _ => Err(e),
        },
    }
}

/// How long an answer is remembered, and how many.
const KEEP: Duration = Duration::from_secs(600);
const MOST: usize = 32;

/// The link, whether the playlist was asked for, and the headers (cookies included).
type Asked = (String, bool, Vec<(String, String)>);

/// Videos, playlists and recorded streams that were looked up lately, so that asking again (the
/// app's window after the browser's check, a second paste) is instant.
#[derive(Default)]
pub struct Recent(Mutex<Vec<(Asked, Instant, Resolution)>>);

impl Recent {
    pub fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
        playlist: bool,
    ) -> Option<Resolution> {
        self.get_at(url, headers, playlist, Instant::now())
    }

    fn get_at(
        &self,
        url: &str,
        headers: &[(String, String)],
        playlist: bool,
        now: Instant,
    ) -> Option<Resolution> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .find(|(k, at, _)| {
                now.duration_since(*at) < KEEP && k.0 == url && k.1 == playlist && k.2 == headers
            })
            .map(|(_, _, r)| r.clone())
    }

    /// Keeps an answer that will still hold in a few minutes: not a failure, not a live stream.
    pub fn put(&self, url: &str, headers: &[(String, String)], playlist: bool, r: &Resolution) {
        let keep = match r {
            Resolution::Media(m) => !m.live,
            Resolution::Stream(s) => !s.live,
            Resolution::Playlist(_) => true,
            _ => false,
        };
        if !keep {
            return;
        }
        let key: Asked = (url.into(), playlist, headers.to_vec());
        let now = Instant::now();
        let mut list = self.0.lock().unwrap();
        list.retain(|(k, at, _)| *k != key && now.duration_since(*at) < KEEP);
        if list.len() >= MOST {
            list.remove(0); // the oldest
        }
        list.push((key, now, r.clone()));
    }

    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
}

pub(crate) fn base_name(title: Option<&str>, fallback: &str) -> String {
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

pub(super) fn is_youtube(url: &str) -> bool {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().and_then(sites::site_of))
        == Some(Site::YouTube)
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

    fn playlist(title: &str) -> Resolution {
        Resolution::Playlist(PlaylistInfo {
            title: title.into(),
            url: "https://s/l".into(),
            entries: vec![],
        })
    }

    fn stream(live: bool) -> Resolution {
        Resolution::Stream(StreamInfo {
            format: crate::stream::Format::Hls,
            heights: vec![],
            has_audio_only: false,
            live,
            duration: None,
        })
    }

    #[test]
    fn answers_are_remembered_for_ten_minutes_per_link_and_headers() {
        let recent = Recent::default();
        let cookie = vec![("Cookie".to_string(), "a=1".to_string())];
        recent.put("https://s/l", &[], false, &playlist("Mix"));
        assert!(recent.get("https://s/l", &[], false).is_some());
        // Another link, the playlist instead of the video, or other cookies: ask again.
        assert!(recent.get("https://s/other", &[], false).is_none());
        assert!(recent.get("https://s/l", &[], true).is_none());
        assert!(recent.get("https://s/l", &cookie, false).is_none());
        let now = Instant::now();
        let ten = Duration::from_secs(600);
        assert!(recent
            .get_at(
                "https://s/l",
                &[],
                false,
                now + ten - Duration::from_secs(5)
            )
            .is_some());
        assert!(recent
            .get_at("https://s/l", &[], false, now + ten)
            .is_none());
        recent.clear();
        assert!(recent.get("https://s/l", &[], false).is_none());
    }

    #[test]
    fn only_answers_that_will_still_hold_are_remembered() {
        let recent = Recent::default();
        for r in [
            Resolution::Direct,
            Resolution::Protected,
            Resolution::Unsupported,
            Resolution::NeedsSignIn,
            Resolution::ToolsMissing {
                tool: "ffmpeg".into(),
            },
            stream(true),
        ] {
            recent.put("https://s/x", &[], false, &r);
            assert!(recent.get("https://s/x", &[], false).is_none(), "{r:?}");
        }
        recent.put("https://s/x", &[], false, &stream(false));
        assert!(recent.get("https://s/x", &[], false).is_some());
    }

    #[test]
    fn only_so_many_answers_are_kept() {
        let recent = Recent::default();
        for i in 0..40 {
            recent.put(&format!("https://s/{i}"), &[], false, &playlist("Mix"));
        }
        assert_eq!(recent.0.lock().unwrap().len(), 32);
        assert!(recent.get("https://s/7", &[], false).is_none());
        assert!(recent.get("https://s/8", &[], false).is_some());
        assert!(recent.get("https://s/39", &[], false).is_some());
        // The same link again takes no second place.
        recent.put("https://s/39", &[], false, &playlist("New"));
        assert!(recent.get("https://s/8", &[], false).is_some());
    }
}
