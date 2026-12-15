//! HLS and DASH streams: read the manifest, download the segments in parallel into a work
//! folder (a finished segment file is the resume state), then join them into one file.
pub mod dash;
pub mod hls;
pub mod run;

use crate::error::{BuddyError, Result};
use crate::http::status_error;
use crate::limiter::Limiter;
use reqwest::header::{HeaderMap, RANGE};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use url::Url;

pub use run::{run_stream, Progress, StreamJob};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Hls,
    Dash,
}

/// How the user chose to save the stream (stored in the download's `spec`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StreamSpec {
    /// Highest picture height wanted; None = the best there is.
    pub height: Option<u32>,
    pub audio_only: bool,
    pub title: Option<String>,
}

pub struct Key {
    pub url: Url,
}

/// One piece of a stream.
pub struct Seg {
    pub url: Url,
    /// First and last byte (inclusive) when the piece is part of a bigger resource.
    pub range: Option<(u64, u64)>,
    pub key: Option<Arc<Key>>,
    pub iv: Option<[u8; 16]>,
}

impl Seg {
    pub fn plain(url: Url) -> Seg {
        Seg {
            url,
            range: None,
            key: None,
            iv: None,
        }
    }
}

/// A list of segments that, joined in order, make one video, audio or muxed file.
pub struct Track {
    pub init: Option<Seg>,
    pub segs: Vec<Seg>,
    /// File extension of the joined track: ts, mp4, aac, mp3...
    pub ext: String,
    pub ended: bool,
}

pub enum Source {
    /// A media playlist still to be read (HLS).
    Playlist(Url),
    Track(Track),
}

/// One quality on offer: optional video and optional separate audio.
pub struct Rendition {
    pub height: Option<u32>,
    pub bandwidth: u64,
    pub video: Option<Source>,
    pub audio: Option<Source>,
}

pub struct Manifest {
    pub format: Format,
    /// Best first.
    pub renditions: Vec<Rendition>,
    /// Audio only, when the stream has a separate audio track.
    pub audio_only: Option<Rendition>,
    pub live: bool,
    pub duration: Option<f64>,
}

/// What the UI shows before the download starts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StreamInfo {
    pub format: Format,
    pub heights: Vec<u32>,
    pub has_audio_only: bool,
    pub live: bool,
    pub duration: Option<f64>,
}

impl Manifest {
    pub fn info(&self) -> StreamInfo {
        let mut heights: Vec<u32> = self.renditions.iter().filter_map(|r| r.height).collect();
        heights.sort_unstable_by(|a, b| b.cmp(a));
        heights.dedup();
        StreamInfo {
            format: self.format,
            heights,
            has_audio_only: self.audio_only.is_some(),
            live: self.live,
            duration: self.duration,
        }
    }

    /// The rendition for a spec: the tallest one that fits, else the smallest there is.
    pub fn pick(&mut self, spec: &StreamSpec) -> Result<Rendition> {
        if spec.audio_only {
            if let Some(a) = self.audio_only.take() {
                return Ok(a);
            }
        }
        if self.renditions.is_empty() {
            return Err(BuddyError::Other(
                "This stream has no video to download.".into(),
            ));
        }
        let idx = match spec.height {
            None => 0,
            Some(h) => self
                .renditions
                .iter()
                .position(|r| r.height.is_none_or(|x| x <= h))
                .unwrap_or(self.renditions.len() - 1),
        };
        Ok(self.renditions.remove(idx))
    }
}

pub fn drm_error() -> BuddyError {
    BuddyError::Coded(
        "E_DRM".into(),
        "This video is protected by DRM. Download Buddy can't save protected videos.".into(),
    )
}

/// Everything a request to the stream's servers needs.
pub struct Net {
    pub client: reqwest::Client,
    pub headers: HeaderMap,
    pub limits: Vec<Arc<Limiter>>,
    keys: Mutex<HashMap<String, Vec<u8>>>,
}

impl Net {
    pub fn new(client: reqwest::Client, headers: HeaderMap, limits: Vec<Arc<Limiter>>) -> Net {
        Net {
            client,
            headers,
            limits,
            keys: Default::default(),
        }
    }

    /// A small resource (manifest, key) in memory.
    pub async fn get(&self, url: &Url) -> Result<Vec<u8>> {
        let r = self
            .client
            .get(url.clone())
            .headers(self.headers.clone())
            .send()
            .await?;
        if !r.status().is_success() {
            return Err(status_error(r.status().as_u16(), r.headers()));
        }
        Ok(r.bytes().await?.to_vec())
    }

    pub async fn get_text(&self, url: &Url) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.get(url).await?).into_owned())
    }

    /// One segment's bytes. `on_bytes` hears about every chunk as it arrives.
    pub async fn get_seg(&self, s: &Seg, on_bytes: &(dyn Fn(u64) + Sync)) -> Result<Vec<u8>> {
        use futures_util::StreamExt;
        let mut req = self.client.get(s.url.clone()).headers(self.headers.clone());
        if let Some((a, b)) = s.range {
            req = req.header(RANGE, format!("bytes={a}-{b}"));
        }
        let r = req.send().await?;
        let code = r.status().as_u16();
        if !(code == 200 || (code == 206 && s.range.is_some())) {
            return Err(status_error(code, r.headers()));
        }
        let skip = if s.range.is_some() && code == 200 {
            s.range.unwrap().0 as usize // the server ignored Range: cut it out ourselves
        } else {
            0
        };
        let mut body = Vec::new();
        let mut st = r.bytes_stream();
        while let Some(c) = st.next().await {
            let c = c?;
            for l in &self.limits {
                l.acquire(c.len() as u64).await;
            }
            on_bytes(c.len() as u64);
            body.extend_from_slice(&c);
        }
        if skip > 0 {
            let (a, b) = s.range.unwrap();
            body = body
                .get(skip..(b as usize + 1).min(body.len()))
                .unwrap_or(&[])
                .to_vec();
            let _ = a;
        }
        match &s.key {
            None => Ok(body),
            Some(k) => {
                let key = self.key(&k.url).await?;
                decrypt(&body, &key, s.iv.unwrap_or([0; 16]))
            }
        }
    }

    async fn key(&self, url: &Url) -> Result<Vec<u8>> {
        if let Some(k) = self.keys.lock().unwrap().get(url.as_str()) {
            return Ok(k.clone());
        }
        let k = self.get(url).await?;
        if k.len() != 16 {
            return Err(BuddyError::Other(
                "The stream's decryption key isn't valid.".into(),
            ));
        }
        self.keys.lock().unwrap().insert(url.to_string(), k.clone());
        Ok(k)
    }
}

/// AES-128-CBC with PKCS#7 padding, the only encryption a normal HLS stream uses.
pub fn decrypt(data: &[u8], key: &[u8], iv: [u8; 16]) -> Result<Vec<u8>> {
    use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
    let k: [u8; 16] = key
        .try_into()
        .map_err(|_| BuddyError::Other("The stream's decryption key isn't valid.".into()))?;
    cbc::Decryptor::<aes::Aes128>::new(&k.into(), &iv.into())
        .decrypt_padded_vec_mut::<Pkcs7>(data)
        .map_err(|_| BuddyError::Other("A video piece couldn't be decrypted.".into()))
}

/// Reads a manifest, whichever format it is.
pub async fn load_manifest(net: &Net, url: &Url) -> Result<Manifest> {
    let text = net.get_text(url).await?;
    let t = text.trim_start();
    if t.starts_with("#EXTM3U") {
        hls::parse_manifest(net, url, text.as_bytes()).await
    } else if t.contains("<MPD") {
        dash::parse_manifest(url, &text)
    } else {
        Err(BuddyError::Other("This link isn't a video stream.".into()))
    }
}

/// True when the link looks like a stream manifest.
pub fn looks_like_manifest(url: &str) -> bool {
    let path = url::Url::parse(url)
        .map(|u| u.path().to_lowercase())
        .unwrap_or_default();
    path.ends_with(".m3u8") || path.ends_with(".mpd")
}
