//! DASH (on-demand): SegmentTemplate (number or timeline), SegmentList, single-file BaseURL.
//! Protected streams (ContentProtection) and live streams are refused.
use super::*;
use roxmltree::Node;

fn bad(m: &str) -> BuddyError {
    BuddyError::Other(format!("This stream's manifest can't be read ({m})."))
}

/// "PT1H2M3.5S" to seconds.
pub fn parse_duration(s: &str) -> Option<f64> {
    let s = s.strip_prefix('P')?;
    let (date, time) = s.split_once('T').unwrap_or((s, ""));
    let mut total = 0.0;
    let mut num = String::new();
    for c in date.chars() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
        } else {
            let n: f64 = num.parse().ok()?;
            total += n * match c {
                'D' => 86400.0,
                _ => 0.0,
            };
            num.clear();
        }
    }
    for c in time.chars() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
        } else {
            let n: f64 = num.parse().ok()?;
            total += n * match c {
                'H' => 3600.0,
                'M' => 60.0,
                'S' => 1.0,
                _ => 0.0,
            };
            num.clear();
        }
    }
    Some(total)
}

/// Fills `$Number$`, `$Time$`, `$Bandwidth$`, `$RepresentationID$` (with an optional `%05d`).
pub fn expand(t: &str, id: &str, bandwidth: u64, number: u64, time: u64) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let Some(j) = rest.find('$') else { break };
        let (name, fmt) = rest[..j]
            .split_once('%')
            .map_or((&rest[..j], ""), |(a, b)| (a, b));
        let width: usize = fmt
            .trim_end_matches('d')
            .trim_start_matches('0')
            .parse()
            .unwrap_or(0);
        let num = |v: u64| format!("{v:0>width$}");
        out.push_str(&match name {
            "" => "$".into(),
            "RepresentationID" => id.into(),
            "Number" => num(number),
            "Bandwidth" => num(bandwidth),
            "Time" => num(time),
            other => format!("${other}$"),
        });
        rest = &rest[j + 1..];
    }
    out.push_str(rest);
    out
}

fn attr<'a>(n: Node<'a, 'a>, k: &str) -> Option<&'a str> {
    n.attribute(k)
}

fn child<'a>(n: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    n.children().find(|c| c.has_tag_name(name))
}

/// The nearest SegmentTemplate / SegmentList / SegmentBase, Representation first.
fn inherited<'a>(chain: &[Node<'a, 'a>], name: &str) -> Option<Node<'a, 'a>> {
    chain.iter().rev().find_map(|n| child(*n, name))
}

fn base_of(chain: &[Node], manifest: &Url) -> Result<Url> {
    let mut u = manifest.clone();
    for n in chain {
        if let Some(b) = child(*n, "BaseURL").and_then(|b| b.text()) {
            u = u.join(b.trim()).map_err(|_| bad("BaseURL"))?;
        }
    }
    Ok(u)
}

fn seg_url(base: &Url, rel: &str) -> Result<Url> {
    base.join(rel).map_err(|_| bad("segment url"))
}

fn representation_track(chain: &[Node], rep: Node, base: &Url, period_s: f64) -> Result<Track> {
    let id = attr(rep, "id").unwrap_or("0");
    let bw: u64 = attr(rep, "bandwidth")
        .and_then(|b| b.parse().ok())
        .unwrap_or(0);
    let mut segs = vec![];
    let mut init = None;
    if let Some(t) = inherited(chain, "SegmentTemplate") {
        let ts: f64 = attr(t, "timescale")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0);
        let media = attr(t, "media").ok_or_else(|| bad("SegmentTemplate media"))?;
        if let Some(i) = attr(t, "initialization") {
            init = Some(Seg::plain(seg_url(base, &expand(i, id, bw, 0, 0))?));
        }
        let start: u64 = attr(t, "startNumber")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        if let Some(tl) = child(t, "SegmentTimeline") {
            let (mut time, mut number) = (0u64, start);
            for s in tl.children().filter(|c| c.has_tag_name("S")) {
                if let Some(t0) = attr(s, "t").and_then(|v| v.parse().ok()) {
                    time = t0;
                }
                let d: u64 = attr(s, "d")
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| bad("S@d"))?;
                let r: i64 = attr(s, "r").and_then(|v| v.parse().ok()).unwrap_or(0);
                let repeat = if r < 0 {
                    // until the end of the period
                    (((period_s * ts) - time as f64) / d as f64).ceil().max(1.0) as i64 - 1
                } else {
                    r
                };
                for _ in 0..=repeat {
                    segs.push(Seg::plain(seg_url(
                        base,
                        &expand(media, id, bw, number, time),
                    )?));
                    time += d;
                    number += 1;
                }
            }
        } else {
            let d: f64 = attr(t, "duration")
                .and_then(|v| v.parse().ok())
                .ok_or_else(|| bad("SegmentTemplate duration"))?;
            let count = (period_s / (d / ts)).ceil() as u64;
            for k in 0..count {
                segs.push(Seg::plain(seg_url(
                    base,
                    &expand(media, id, bw, start + k, (k as f64 * d) as u64),
                )?));
            }
        }
    } else if let Some(l) = inherited(chain, "SegmentList") {
        if let Some(i) = child(l, "Initialization").and_then(|i| attr(i, "sourceURL")) {
            init = Some(Seg::plain(seg_url(base, i)?));
        }
        for s in l.children().filter(|c| c.has_tag_name("SegmentURL")) {
            let m = attr(s, "media").ok_or_else(|| bad("SegmentURL media"))?;
            let mut seg = Seg::plain(seg_url(base, m)?);
            if let Some((a, b)) = attr(s, "mediaRange").and_then(|r| r.split_once('-')) {
                seg.range = Some((
                    a.parse().map_err(|_| bad("range"))?,
                    b.parse().map_err(|_| bad("range"))?,
                ));
            }
            segs.push(seg);
        }
    } else {
        // SegmentBase or nothing: the BaseURL is the whole media file.
        segs.push(Seg::plain(base.clone()));
    }
    if segs.is_empty() {
        return Err(bad("no segments"));
    }
    Ok(Track {
        init,
        segs,
        ext: "mp4".into(),
        ended: true,
    })
}

pub fn parse_manifest(url: &Url, text: &str) -> Result<Manifest> {
    let doc = roxmltree::Document::parse(text).map_err(|_| bad("xml"))?;
    let mpd = doc.root_element();
    if attr(mpd, "type") == Some("dynamic") {
        return Err(BuddyError::Coded(
            "E_LIVE_DASH".into(),
            "Live DASH streams aren't supported yet.".into(),
        ));
    }
    if mpd
        .descendants()
        .any(|n| n.has_tag_name("ContentProtection"))
    {
        return Err(drm_error());
    }
    let duration = attr(mpd, "mediaPresentationDuration").and_then(parse_duration);
    let period = child(mpd, "Period").ok_or_else(|| bad("Period"))?;
    let period_s = attr(period, "duration")
        .and_then(parse_duration)
        .or(duration)
        .unwrap_or(0.0);
    let mut videos = vec![];
    let mut audios = vec![];
    for set in period
        .children()
        .filter(|c| c.has_tag_name("AdaptationSet"))
    {
        let kind = attr(set, "contentType")
            .or_else(|| attr(set, "mimeType"))
            .unwrap_or("");
        let reps: Vec<_> = set
            .children()
            .filter(|c| c.has_tag_name("Representation"))
            .collect();
        for rep in reps {
            let kind = if kind.is_empty() {
                attr(rep, "mimeType").unwrap_or("")
            } else {
                kind
            };
            let chain = [mpd, period, set, rep];
            let base = base_of(&chain, url)?;
            let is_video = kind.starts_with("video");
            let is_audio = kind.starts_with("audio");
            if !is_video && !is_audio {
                continue; // subtitles, thumbnails
            }
            let track = representation_track(&chain, rep, &base, period_s)?;
            let bw = attr(rep, "bandwidth")
                .and_then(|b| b.parse().ok())
                .unwrap_or(0);
            let height = attr(rep, "height").and_then(|h| h.parse().ok());
            let r = Rendition {
                height,
                bandwidth: bw,
                video: if is_video {
                    Some(Source::Track(track))
                } else {
                    None
                },
                audio: None,
            };
            if is_video {
                videos.push(r);
            } else {
                audios.push(Rendition {
                    height: None,
                    bandwidth: bw,
                    video: None,
                    audio: Some(Source::Track(
                        // (the track was moved above only for video)
                        representation_track(&chain, rep, &base, period_s)?,
                    )),
                });
            }
        }
    }
    audios.sort_by_key(|a| std::cmp::Reverse(a.bandwidth));
    videos.sort_by(|a, b| (b.height, b.bandwidth).cmp(&(a.height, a.bandwidth)));
    // Each video quality gets the best audio track (a second copy of it).
    let best_audio = audios.first().and_then(|a| match &a.audio {
        Some(Source::Track(t)) => Some(Track {
            init: t.init.as_ref().map(clone_seg),
            segs: t.segs.iter().map(clone_seg).collect(),
            ext: t.ext.clone(),
            ended: true,
        }),
        _ => None,
    });
    let audio_only = audios.into_iter().next();
    let mut renditions = videos;
    if let Some(a) = &best_audio {
        for r in renditions.iter_mut() {
            r.audio = Some(Source::Track(Track {
                init: a.init.as_ref().map(clone_seg),
                segs: a.segs.iter().map(clone_seg).collect(),
                ext: a.ext.clone(),
                ended: true,
            }));
        }
    }
    if renditions.is_empty() && audio_only.is_none() {
        return Err(bad("no media"));
    }
    Ok(Manifest {
        format: Format::Dash,
        renditions,
        audio_only,
        live: false,
        duration,
    })
}

fn clone_seg(s: &Seg) -> Seg {
    Seg {
        url: s.url.clone(),
        range: s.range,
        key: None,
        iv: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(parse_duration("PT24S"), Some(24.0));
        assert_eq!(parse_duration("PT1H2M3.5S"), Some(3723.5));
        assert_eq!(parse_duration("nonsense"), None);
    }

    #[test]
    fn template_expansion() {
        assert_eq!(
            expand("$RepresentationID$/seg-$Number%05d$.m4s", "v1", 5, 3, 0),
            "v1/seg-00003.m4s"
        );
        assert_eq!(expand("t$Time$.m4s", "v1", 5, 3, 4000), "t4000.m4s");
        assert_eq!(expand("a$$b", "v1", 5, 3, 0), "a$b");
    }

    #[test]
    fn number_template_counts_segments() {
        let mpd = r#"<MPD type="static" mediaPresentationDuration="PT10S"><Period><AdaptationSet mimeType="video/mp4"><Representation id="r" bandwidth="1" height="360"><SegmentTemplate timescale="1" duration="2" startNumber="1" initialization="i.mp4" media="s$Number$.m4s"/></Representation></AdaptationSet></Period></MPD>"#;
        let mut m = parse_manifest(&Url::parse("http://h/x/m.mpd").unwrap(), mpd).unwrap();
        assert_eq!(m.info().heights, vec![360]);
        let r = m.pick(&StreamSpec::default()).unwrap();
        let Some(Source::Track(t)) = r.video else {
            panic!()
        };
        assert_eq!(t.segs.len(), 5);
        assert_eq!(t.segs[4].url.as_str(), "http://h/x/s5.m4s");
        assert_eq!(t.init.unwrap().url.as_str(), "http://h/x/i.mp4");
    }

    #[test]
    fn protected_is_refused() {
        let mpd = r#"<MPD type="static"><Period><AdaptationSet mimeType="video/mp4"><ContentProtection schemeIdUri="urn:uuid:x"/><Representation id="r"><BaseURL>a.mp4</BaseURL></Representation></AdaptationSet></Period></MPD>"#;
        let e = parse_manifest(&Url::parse("http://h/m.mpd").unwrap(), mpd)
            .err()
            .unwrap();
        assert_eq!(e.code(), "E_DRM");
    }
}
