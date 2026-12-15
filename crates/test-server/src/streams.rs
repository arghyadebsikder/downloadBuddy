//! HLS and DASH test streams. Segment bytes are a pure function of (seed, index) so a test can
//! compute the expected file without ffmpeg; the files are not real video.
//!
//! HLS:  /hls/{vod|vodaudio|aes|aesiv|fmp4|byterange|flaky|live|drm}/master.m3u8 (live: index.m3u8)
//! DASH: /dash/{template|timeline|list|drm}/manifest.mpd
use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};
use axum::{
    extract::Path,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};

pub const SEG: usize = 60_000;
pub const SEGMENTS: usize = 12;
pub const INIT_LEN: usize = 500;
/// Live streams add a segment every this many milliseconds.
pub const LIVE_MS: u64 = 600;
pub const LIVE_SEED: u64 = 33;
pub const AES_KEY: [u8; 16] = *b"0123456789abcdef";

/// Plain bytes of segment `i` of the stream with `seed`.
pub fn seg_plain(seed: u64, i: usize) -> Vec<u8> {
    let mut b = vec![0u8; SEG];
    crate::fill(seed, 0, (i * SEG) as u64, &mut b);
    b
}

/// Init segment bytes of the stream with `seed`.
pub fn init_plain(seed: u64) -> Vec<u8> {
    let mut b = vec![0u8; INIT_LEN];
    crate::fill(seed, 1, 0, &mut b);
    b
}

/// Explicit IV used by /hls/aesiv for segment `i`.
pub fn explicit_iv(i: usize) -> [u8; 16] {
    let mut iv = [0xA0u8; 16];
    iv[15] = i as u8;
    iv
}

fn encrypt(data: &[u8], iv: [u8; 16]) -> Vec<u8> {
    cbc::Encryptor::<aes::Aes128>::new(&AES_KEY.into(), &iv.into())
        .encrypt_padded_vec_mut::<Pkcs7>(data)
}

fn text(ct: &'static str, body: String) -> Response {
    ([(header::CONTENT_TYPE, ct)], body).into_response()
}
fn bin(body: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, "application/octet-stream")], body).into_response()
}
const M3U8: &str = "application/vnd.apple.mpegurl";

fn seed_of(variant: &str) -> u64 {
    match variant {
        "v360" => 360,
        "v720" => 720,
        "audio" | "a1" => 5,
        _ => 100,
    }
}

fn hls_media(kind: &str, variant: &str) -> String {
    let seed = seed_of(variant);
    let mut s = String::from(
        "#EXTM3U\n#EXT-X-VERSION:6\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:0\n",
    );
    match kind {
        "aes" => s += "#EXT-X-KEY:METHOD=AES-128,URI=\"../key.bin\"\n",
        "drm" => s += "#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://license\",KEYFORMAT=\"com.apple.streamingkeydelivery\",KEYFORMATVERSIONS=\"1\"\n",
        "fmp4" => s += "#EXT-X-MAP:URI=\"init.mp4\"\n",
        _ => {}
    }
    for i in 0..SEGMENTS {
        if kind == "aesiv" {
            if i == 0 {
                let iv: String = explicit_iv(0).iter().map(|b| format!("{b:02x}")).collect();
                s += &format!("#EXT-X-KEY:METHOD=AES-128,URI=\"../key.bin\",IV=0x{iv}\n");
            } else {
                // a new IV for every segment, as real encoders do
                let iv: String = explicit_iv(i).iter().map(|b| format!("{b:02x}")).collect();
                s += &format!("#EXT-X-KEY:METHOD=AES-128,URI=\"../key.bin\",IV=0x{iv}\n");
            }
        }
        s += "#EXTINF:2.0,\n";
        if kind == "byterange" {
            if i == 0 {
                s += &format!("#EXT-X-BYTERANGE:{SEG}@0\n");
            } else {
                s += &format!("#EXT-X-BYTERANGE:{SEG}\n");
            }
            s += &format!("all.ts?seed={seed}\n");
        } else if kind == "fmp4" {
            s += &format!("seg{i}.m4s\n");
        } else {
            s += &format!("seg{i}.ts\n");
        }
    }
    s + "#EXT-X-ENDLIST\n"
}

fn hls_master(kind: &str) -> String {
    let mut s = String::from("#EXTM3U\n#EXT-X-VERSION:6\n");
    if kind == "vodaudio" {
        s += "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",NAME=\"English\",LANGUAGE=\"en\",DEFAULT=YES,AUTOSELECT=YES,URI=\"audio/index.m3u8\"\n";
        s += "#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360,CODECS=\"avc1.4d401e\",AUDIO=\"aud\"\nv360/index.m3u8\n";
        s += "#EXT-X-STREAM-INF:BANDWIDTH=2000000,RESOLUTION=1280x720,CODECS=\"avc1.4d401f\",AUDIO=\"aud\"\nv720/index.m3u8\n";
    } else {
        s += "#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360\nv360/index.m3u8\n";
        s += "#EXT-X-STREAM-INF:BANDWIDTH=2000000,RESOLUTION=1280x720\nv720/index.m3u8\n";
    }
    s
}

struct Live {
    start: Instant,
}

fn live_playlist(live: &Live, end_at: Option<u64>) -> String {
    let now = live.start.elapsed().as_millis() as u64 / LIVE_MS;
    let newest = end_at.map_or(now, |e| now.min(e - 1));
    let first = newest.saturating_sub(5);
    let mut s = format!(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:{first}\n"
    );
    for i in first..=newest {
        s += &format!("#EXTINF:0.6,\nlive{i}.ts\n");
    }
    if end_at.is_some_and(|e| now >= e - 1) {
        s += "#EXT-X-ENDLIST\n";
    }
    s
}

fn range_of(h: &HeaderMap, len: usize) -> Option<(usize, usize)> {
    let r = h
        .get(header::RANGE)?
        .to_str()
        .ok()?
        .strip_prefix("bytes=")?;
    let (a, b) = r.split_once('-')?;
    let a: usize = a.parse().ok()?;
    let b = b.parse::<usize>().map_or(len - 1, |b| b.min(len - 1));
    (a <= b).then_some((a, b))
}

async fn hls(
    flaky: Arc<Mutex<HashMap<String, u32>>>,
    live: Arc<Live>,
    Path((kind, file)): Path<(String, String)>,
    q: axum::extract::Query<HashMap<String, String>>,
    h: HeaderMap,
) -> Response {
    let parts: Vec<&str> = file.split('/').collect();
    match parts.as_slice() {
        ["master.m3u8"] => text(M3U8, hls_master(&kind)),
        ["index.m3u8"] if kind == "live" => {
            let end = q.get("end").and_then(|e| e.parse().ok());
            text(M3U8, live_playlist(&live, end))
        }
        ["key.bin"] => bin(AES_KEY.to_vec()),
        [variant, "index.m3u8"] => text(M3U8, hls_media(&kind, variant)),
        [file] if file.starts_with("live") && kind == "live" => {
            let i: usize = file
                .trim_start_matches("live")
                .trim_end_matches(".ts")
                .parse()
                .unwrap_or(0);
            bin(seg_plain(LIVE_SEED, i))
        }
        [_, "all.ts"] if kind == "byterange" => {
            let seed = q.get("seed").and_then(|s| s.parse().ok()).unwrap_or(100);
            let total = SEG * SEGMENTS;
            let mut all = vec![0u8; total];
            crate::fill(seed, 0, 0, &mut all);
            match range_of(&h, total) {
                Some((a, b)) => (
                    StatusCode::PARTIAL_CONTENT,
                    [(header::CONTENT_RANGE, format!("bytes {a}-{b}/{total}"))],
                    all[a..=b].to_vec(),
                )
                    .into_response(),
                None => bin(all),
            }
        }
        [variant, f] if f.starts_with("seg") || *f == "init.mp4" => {
            let seed = seed_of(variant);
            if *f == "init.mp4" {
                return bin(init_plain(seed));
            }
            let i: usize = f
                .trim_start_matches("seg")
                .split('.')
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            if kind == "flaky" && i % 2 == 0 {
                let mut m = flaky.lock().unwrap();
                let n = m.entry(format!("{variant}/{f}")).or_insert(0);
                *n += 1;
                if *n == 1 {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
            }
            if kind == "slow" {
                tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            }
            let plain = seg_plain(seed, i);
            match kind.as_str() {
                "aes" => {
                    let mut iv = [0u8; 16];
                    iv[8..].copy_from_slice(&(i as u64).to_be_bytes()); // implicit IV: the media sequence number
                    bin(encrypt(&plain, iv))
                }
                "aesiv" => bin(encrypt(&plain, explicit_iv(i))),
                _ => bin(plain),
            }
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn dash_manifest(kind: &str) -> String {
    let protection = if kind == "drm" {
        "<ContentProtection schemeIdUri=\"urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed\"/>"
    } else {
        ""
    };
    let template = |rep: &str| {
        match kind {
        "timeline" => format!(
            "<SegmentTemplate timescale=\"1000\" initialization=\"{rep}/init.mp4\" media=\"{rep}/t$Time$.m4s\"><SegmentTimeline><S t=\"0\" d=\"2000\" r=\"5\"/><S d=\"2000\" r=\"5\"/></SegmentTimeline></SegmentTemplate>"
        ),
        "list" => {
            let mut s = format!("<SegmentList duration=\"2\"><Initialization sourceURL=\"{rep}/init.mp4\"/>");
            for i in 0..SEGMENTS {
                s += &format!("<SegmentURL media=\"{rep}/seg{i}.m4s\"/>");
            }
            s + "</SegmentList>"
        }
        _ => format!(
            "<SegmentTemplate timescale=\"1\" duration=\"2\" startNumber=\"1\" initialization=\"$RepresentationID$/init.mp4\" media=\"$RepresentationID$/seg-$Number%05d$.m4s\"/>"
        ),
    }
    };
    format!(
        "<?xml version=\"1.0\"?>\n<MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" type=\"static\" mediaPresentationDuration=\"PT24S\" minBufferTime=\"PT2S\">\
<BaseURL>./</BaseURL><Period>\
<AdaptationSet contentType=\"video\" mimeType=\"video/mp4\">{protection}\
<Representation id=\"v360\" bandwidth=\"800000\" width=\"640\" height=\"360\" codecs=\"avc1.4d401e\">{t360}</Representation>\
<Representation id=\"v720\" bandwidth=\"2000000\" width=\"1280\" height=\"720\" codecs=\"avc1.4d401f\">{t720}</Representation>\
</AdaptationSet>\
<AdaptationSet contentType=\"audio\" mimeType=\"audio/mp4\" lang=\"en\">\
<Representation id=\"a1\" bandwidth=\"128000\" codecs=\"mp4a.40.2\">{ta}</Representation>\
</AdaptationSet></Period></MPD>",
        t360 = template("v360"),
        t720 = template("v720"),
        ta = template("a1"),
    )
}

async fn dash(Path((kind, file)): Path<(String, String)>) -> Response {
    if file == "manifest.mpd" {
        return text("application/dash+xml", dash_manifest(&kind));
    }
    let parts: Vec<&str> = file.split('/').collect();
    let [rep, f] = parts.as_slice() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let seed = seed_of(rep);
    if *f == "init.mp4" {
        return bin(init_plain(seed));
    }
    // seg-00003.m4s (number, starts at 1), segN.m4s (index) or tTIME.m4s (milliseconds)
    let stem = f.trim_end_matches(".m4s");
    let i = if let Some(n) = stem.strip_prefix("seg-") {
        n.parse::<usize>().unwrap_or(1) - 1
    } else if let Some(n) = stem.strip_prefix("seg") {
        n.parse().unwrap_or(0)
    } else if let Some(t) = stem.strip_prefix('t') {
        t.parse::<usize>().unwrap_or(0) / 2000
    } else {
        return StatusCode::NOT_FOUND.into_response();
    };
    bin(seg_plain(seed, i))
}

pub fn router<S: Clone + Send + Sync + 'static>() -> Router<S> {
    let flaky = Arc::new(Mutex::new(HashMap::new()));
    let live = Arc::new(Live {
        start: Instant::now(),
    });
    Router::new()
        .route(
            "/hls/{kind}/{*file}",
            get(move |p, q, h| hls(flaky.clone(), live.clone(), p, q, h)),
        )
        .route("/dash/{kind}/{*file}", get(dash))
}
