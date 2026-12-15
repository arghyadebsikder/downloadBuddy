//! HLS: master and media playlists, AES-128, byte ranges, init maps, DRM refusal.
use super::*;
use m3u8_rs::{AlternativeMediaType, KeyMethod, Playlist};

fn bad(_: impl std::fmt::Debug) -> BuddyError {
    BuddyError::Other("This stream's playlist can't be read.".into())
}

fn join(base: &Url, rel: &str) -> Result<Url> {
    base.join(rel).map_err(bad)
}

/// A manifest URL gives either a list of qualities (master) or one quality (media playlist).
pub async fn parse_manifest(net: &Net, url: &Url, bytes: &[u8]) -> Result<Manifest> {
    match m3u8_rs::parse_playlist_res(bytes).map_err(bad)? {
        Playlist::MasterPlaylist(m) => {
            if m.session_key.iter().any(|k| is_drm(&k.0)) {
                return Err(drm_error());
            }
            let mut renditions: Vec<Rendition> = vec![];
            for v in m.variants.iter().filter(|v| !v.is_i_frame) {
                let audio = v
                    .audio
                    .as_ref()
                    .and_then(|g| pick_audio(&m.alternatives, g))
                    .map(|u| join(url, &u))
                    .transpose()?
                    .map(Source::Playlist);
                renditions.push(Rendition {
                    height: v.resolution.as_ref().map(|r| r.height as u32),
                    bandwidth: v.bandwidth,
                    video: Some(Source::Playlist(join(url, &v.uri)?)),
                    audio,
                });
            }
            renditions.sort_by(|a, b| (b.height, b.bandwidth).cmp(&(a.height, a.bandwidth)));
            let audio_only = m
                .alternatives
                .iter()
                .filter(|a| a.media_type == AlternativeMediaType::Audio && a.uri.is_some())
                .max_by_key(|a| a.default)
                .and_then(|a| join(url, a.uri.as_ref().unwrap()).ok())
                .map(|u| Rendition {
                    height: None,
                    bandwidth: 0,
                    video: None,
                    audio: Some(Source::Playlist(u)),
                });
            // Keys and the live flag live in the media playlists: read the first one.
            let (mut live, mut duration) = (false, None);
            if let Some(Source::Playlist(u)) = renditions.first().and_then(|r| r.video.as_ref()) {
                let (t, _, _, d) = load_track(net, u).await?;
                live = !t.ended;
                duration = (!live).then_some(d);
            }
            Ok(Manifest {
                format: Format::Hls,
                renditions,
                audio_only,
                live,
                duration,
            })
        }
        Playlist::MediaPlaylist(p) => {
            let live = !p.end_list;
            let duration = Some(p.segments.iter().map(|s| s.duration as f64).sum());
            let track = media_track(url, &p)?;
            Ok(Manifest {
                format: Format::Hls,
                renditions: vec![Rendition {
                    height: None,
                    bandwidth: 0,
                    video: Some(Source::Track(track)),
                    audio: None,
                }],
                audio_only: None,
                live,
                duration: if live { None } else { duration },
            })
        }
    }
}

fn pick_audio(alts: &[m3u8_rs::AlternativeMedia], group: &str) -> Option<String> {
    let mut a: Vec<_> = alts
        .iter()
        .filter(|a| a.media_type == AlternativeMediaType::Audio && a.group_id == group)
        .collect();
    a.sort_by_key(|a| !(a.default || a.autoselect));
    a.first().and_then(|a| a.uri.clone())
}

fn is_drm(k: &m3u8_rs::Key) -> bool {
    match &k.method {
        KeyMethod::None => false,
        KeyMethod::AES128 => !matches!(k.keyformat.as_deref(), None | Some("identity")),
        _ => true, // SAMPLE-AES, SAMPLE-AES-CTR...
    }
}

fn parse_iv(s: &str) -> Option<[u8; 16]> {
    let h = s.trim_start_matches("0x").trim_start_matches("0X");
    let h = format!("{h:0>32}");
    let mut out = [0u8; 16];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(h.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

fn ext_of(url: &Url, has_map: bool) -> &'static str {
    let p = url.path().to_lowercase();
    let e = p.rsplit('.').next().unwrap_or("");
    match e {
        "m4s" | "mp4" | "cmfv" | "cmfa" | "m4a" | "m4v" => "mp4",
        "aac" => "aac",
        "mp3" => "mp3",
        _ if has_map => "mp4",
        _ => "ts",
    }
}

/// Turns a media playlist into a track. Keys, init maps and byte-range offsets carry over from one
/// segment to the next, as the format says.
pub fn media_track(base: &Url, p: &m3u8_rs::MediaPlaylist) -> Result<Track> {
    let mut key: Option<Arc<super::Key>> = None;
    let mut key_iv: Option<[u8; 16]> = None;
    let mut init: Option<Seg> = None;
    let mut next_off: HashMap<String, u64> = HashMap::new();
    let mut segs = vec![];
    for (i, s) in p.segments.iter().enumerate() {
        if let Some(k) = &s.key {
            if is_drm(k) {
                return Err(drm_error());
            }
            key = match (&k.method, &k.uri) {
                (KeyMethod::AES128, Some(u)) => Some(Arc::new(super::Key {
                    url: join(base, u)?,
                })),
                _ => None,
            };
            key_iv = k.iv.as_deref().and_then(parse_iv);
        }
        if let Some(m) = &s.map {
            if init.is_none() {
                init = Some(Seg {
                    url: join(base, &m.uri)?,
                    range: m.byte_range.as_ref().map(|r| {
                        let o = r.offset.unwrap_or(0);
                        (o, o + r.length - 1)
                    }),
                    key: None,
                    iv: None,
                });
            }
        }
        let url = join(base, &s.uri)?;
        let range = s.byte_range.as_ref().map(|r| {
            let o = r
                .offset
                .unwrap_or_else(|| next_off.get(url.as_str()).copied().unwrap_or(0));
            next_off.insert(url.to_string(), o + r.length);
            (o, o + r.length - 1)
        });
        let iv = key.as_ref().map(|_| {
            key_iv.unwrap_or_else(|| {
                let mut iv = [0u8; 16];
                iv[8..].copy_from_slice(&(p.media_sequence + i as u64).to_be_bytes());
                iv
            })
        });
        segs.push(Seg {
            url,
            range,
            key: key.clone(),
            iv,
        });
    }
    let ext = segs
        .first()
        .map(|s| ext_of(&s.url, init.is_some()))
        .unwrap_or("ts");
    Ok(Track {
        init,
        segs,
        ext: ext.into(),
        ended: p.end_list,
    })
}

/// Reads a media playlist from the network.
pub async fn load_track(net: &Net, url: &Url) -> Result<(Track, u64, f64, f64)> {
    let bytes = net.get(url).await?;
    match m3u8_rs::parse_playlist_res(&bytes).map_err(bad)? {
        Playlist::MediaPlaylist(p) => Ok((
            media_track(url, &p)?,
            p.media_sequence,
            p.target_duration as f64,
            p.segments.iter().map(|s| s.duration as f64).sum(),
        )),
        Playlist::MasterPlaylist(_) => Err(BuddyError::Other(
            "This stream's playlist can't be read.".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(text: &str) -> Result<Track> {
        let base = Url::parse("http://h/a/b/index.m3u8").unwrap();
        match m3u8_rs::parse_playlist_res(text.as_bytes()).unwrap() {
            Playlist::MediaPlaylist(p) => media_track(&base, &p),
            _ => unreachable!(),
        }
    }

    #[test]
    fn key_and_iv_carry_over() {
        let t = track("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:7\n#EXT-X-KEY:METHOD=AES-128,URI=\"../k.bin\"\n#EXTINF:2,\na.ts\n#EXTINF:2,\nb.ts\n#EXT-X-ENDLIST\n").unwrap();
        assert_eq!(t.segs.len(), 2);
        assert_eq!(
            t.segs[0].key.as_ref().unwrap().url.as_str(),
            "http://h/a/k.bin"
        );
        assert!(t.segs[1].key.is_some());
        assert_eq!(t.segs[1].iv.unwrap()[15], 8); // implicit IV = media sequence
        assert_eq!(t.segs[0].url.as_str(), "http://h/a/b/a.ts");
        assert!(t.ended);
    }

    #[test]
    fn byte_ranges_follow_each_other() {
        let t = track("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\n#EXT-X-BYTERANGE:100@0\nall.ts\n#EXTINF:2,\n#EXT-X-BYTERANGE:100\nall.ts\n#EXT-X-ENDLIST\n").unwrap();
        assert_eq!(t.segs[0].range, Some((0, 99)));
        assert_eq!(t.segs[1].range, Some((100, 199)));
    }

    #[test]
    fn init_map_makes_it_mp4() {
        let t = track("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:2,\ns0.m4s\n#EXT-X-ENDLIST\n").unwrap();
        assert!(t.init.is_some());
        assert_eq!(t.ext, "mp4");
    }

    #[test]
    fn drm_is_refused() {
        let e = track("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\",KEYFORMAT=\"com.apple.streamingkeydelivery\"\n#EXTINF:2,\na.ts\n#EXT-X-ENDLIST\n").err().unwrap();
        assert_eq!(e.code(), "E_DRM");
        let e = track("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-KEY:METHOD=AES-128,URI=\"x\",KEYFORMAT=\"urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed\"\n#EXTINF:2,\na.ts\n#EXT-X-ENDLIST\n").err().unwrap();
        assert_eq!(e.code(), "E_DRM");
    }

    #[test]
    fn explicit_iv_is_padded() {
        assert_eq!(parse_iv("0x01").unwrap()[15], 1);
        assert_eq!(
            parse_iv("0xA0A0A0A0A0A0A0A0A0A0A0A0A0A0A001").unwrap()[0],
            0xA0
        );
    }
}
