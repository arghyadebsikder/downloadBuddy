//! Local HTTP server that serves deterministic files and misbehaves on demand.
//! See the build guide, "The test server". Used by every version's tests.
pub mod streams;

use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type Q = Query<HashMap<String, String>>;

#[derive(Default)]
struct St {
    hits: Mutex<HashMap<String, (u32, Option<Instant>)>>,
}

/// Starts the server on `addr` (port 0 = any) and returns the bound address.
pub async fn serve(addr: SocketAddr) -> SocketAddr {
    let st = Arc::new(St::default());
    let app = Router::new()
        .route("/file/{size}", get(file))
        .route("/redirect/{n}/{*rest}", get(redirect))
        .route("/secret/{size}", get(secret))
        .route("/sums/{size}", get(sums))
        .route(
            "/post-only/{size}",
            get(|| async { StatusCode::METHOD_NOT_ALLOWED }).post(post_file),
        )
        .route(
            "/page",
            get(|| async { ([(header::CONTENT_TYPE, "text/html")], "<html>hi</html>") }),
        )
        .route("/og", get(og))
        .route("/og-moved", get(|| async { moved("/og".into()) }))
        .route("/og-away", get(og_away))
        .route(
            "/og-slow",
            get(|h: HeaderMap| async {
                tokio::time::sleep(Duration::from_secs(8)).await;
                og(h).await
            }),
        )
        .with_state(st)
        .merge(streams::router());
    let l = tokio::net::TcpListener::bind(addr).await.unwrap();
    let bound = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    bound
}

/// A video page with `og:` tags. Its title repeats the User-Agent and cookies it was asked with.
async fn og(h: HeaderMap) -> Response {
    let sent = |k: header::HeaderName| {
        h.get(k)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };
    let page = format!(
        "<!DOCTYPE html><html><head><title>Fallback</title>\
         <meta property=\"og:title\" content=\"Clip &amp; {} {}\">\
         <meta property=\"og:image\" content=\"https://img.invalid/t.jpg\">\
         </head><body>video</body></html>",
        sent(header::USER_AGENT),
        sent(header::COOKIE),
    );
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], page).into_response()
}

fn moved(to: String) -> Response {
    (StatusCode::FOUND, [(header::LOCATION, to)]).into_response()
}

/// Sends the visitor to another host (the same server under its other name).
async fn og_away(h: HeaderMap) -> Response {
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok());
    let port = host.and_then(|h| h.rsplit_once(':')).map_or("80", |p| p.1);
    moved(format!("http://localhost:{port}/og"))
}

/// The byte at `offset` of the file is a pure function of (seed, version, offset).
pub fn fill(seed: u64, version: u64, offset: u64, buf: &mut [u8]) {
    let key = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (version << 40);
    for (i, b) in buf.iter_mut().enumerate() {
        let o = offset + i as u64;
        let mut z = (o / 8)
            .wrapping_add(key)
            .wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        *b = (z >> ((o % 8) * 8)) as u8;
    }
}

fn parse_size(s: &str) -> Option<u64> {
    let s = s.to_ascii_lowercase();
    let (n, m) = match s.chars().last()? {
        'k' => (&s[..s.len() - 1], 1024),
        'm' => (&s[..s.len() - 1], 1024 * 1024),
        'g' => (&s[..s.len() - 1], 1024 * 1024 * 1024),
        _ => (&s[..], 1),
    };
    n.parse::<u64>().ok().map(|n| n * m)
}

fn parse_dur(s: &str) -> Option<Duration> {
    let (n, m) = match s.chars().last()? {
        's' => (&s[..s.len() - 1], 1.0),
        'm' => (&s[..s.len() - 1], 60.0),
        _ => (s, 1.0),
    };
    n.parse::<f64>()
        .ok()
        .map(|n| Duration::from_secs_f64(n * m))
}

async fn secret(State(st): State<Arc<St>>, p: Path<u64>, q: Q, h: HeaderMap, uri: Uri) -> Response {
    let ok = h
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|c| c.contains("session=ok"));
    if !ok {
        return StatusCode::FORBIDDEN.into_response();
    }
    file(State(st), p, q, h, uri).await
}

/// A checksum list for `/file/{size}?seed=`: "<sha256>  <name>". `?bad` sends a wrong hash.
async fn sums(Path(size): Path<u64>, Query(q): Q) -> String {
    use sha2::{Digest, Sha256};
    let seed: u64 = q.get("seed").and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut off = 0;
    while off < size {
        let n = (size - off).min(1 << 20) as usize;
        fill(seed, 0, off, &mut buf[..n]);
        h.update(&buf[..n]);
        off += n as u64;
    }
    let mut sum = h.finalize().to_vec();
    if q.contains_key("bad") {
        sum[0] ^= 0xff;
    }
    let hex: String = sum.iter().map(|b| format!("{b:02x}")).collect();
    format!("{hex}  tool.bin\n")
}

/// A download that only works with POST (a form submit): GET is refused.
async fn post_file(Path(size): Path<u64>) -> Response {
    let mut buf = vec![0u8; size as usize];
    fill(1, 0, 0, &mut buf);
    ([(header::CONTENT_TYPE, "application/octet-stream")], buf).into_response()
}

async fn redirect(Path((n, rest)): Path<(u32, String)>, uri: Uri) -> Response {
    let q = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
    let loc = if n == 0 {
        format!("/{rest}{q}")
    } else {
        format!("/redirect/{}/{rest}{q}", n - 1)
    };
    (StatusCode::FOUND, [(header::LOCATION, loc)]).into_response()
}

async fn file(
    State(st): State<Arc<St>>,
    Path(size): Path<u64>,
    Query(q): Q,
    h: HeaderMap,
    uri: Uri,
) -> Response {
    let key = uri
        .path_and_query()
        .map(|p| p.to_string())
        .unwrap_or_default();
    let (count, elapsed) = {
        let mut m = st.hits.lock().unwrap();
        let e = m.entry(key).or_insert((0, None));
        e.0 += 1;
        let first = *e.1.get_or_insert_with(Instant::now);
        (e.0, first.elapsed())
    };
    if let Some(code) = q.get("status").and_then(|s| s.parse::<u16>().ok()) {
        let times: u32 = q
            .get("times")
            .and_then(|t| t.parse().ok())
            .unwrap_or(u32::MAX);
        if count <= times {
            let mut r = StatusCode::from_u16(code).unwrap().into_response();
            if let Some(ra) = q.get("retry_after") {
                r.headers_mut()
                    .insert(header::RETRY_AFTER, ra.parse().unwrap());
            }
            return r;
        }
    }
    if q.get("expire_after")
        .and_then(|d| parse_dur(d))
        .is_some_and(|d| elapsed > d)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let version = q
        .get("change_after")
        .and_then(|d| parse_dur(d))
        .is_some_and(|d| elapsed > d) as u64;
    let seed: u64 = q.get("seed").and_then(|s| s.parse().ok()).unwrap_or(1);
    let etag = format!("\"{size}-{seed}-{version}\"");
    let lm = format!("Wed, 0{} Jan 2025 00:00:00 GMT", version + 1);

    let mut range = None;
    if !q.contains_key("noranges") {
        let if_range_ok = h
            .get(header::IF_RANGE)
            .and_then(|v| v.to_str().ok())
            .map_or(true, |v| v == etag || v == lm);
        if let (true, Some(r)) = (
            if_range_ok,
            h.get(header::RANGE).and_then(|v| v.to_str().ok()),
        ) {
            if let Some(r) = r.strip_prefix("bytes=") {
                let (a, b) = r.split_once('-').unwrap_or((r, ""));
                range = match (a.parse::<u64>(), b.parse::<u64>()) {
                    (Ok(a), Ok(b)) => Some((a, b.min(size.saturating_sub(1)))),
                    (Ok(a), Err(_)) => Some((a, size.saturating_sub(1))),
                    (Err(_), Ok(n)) => Some((size.saturating_sub(n), size.saturating_sub(1))),
                    _ => None,
                };
            }
        }
    }
    if let Some((a, b)) = range {
        if a >= size || a > b {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{size}"))],
            )
                .into_response();
        }
    }
    let (start, end, status) = match range {
        Some((a, b)) => (a, b + 1, StatusCode::PARTIAL_CONTENT),
        None => (0, size, StatusCode::OK),
    };

    let mut rb = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::ETAG, &etag)
        .header(header::LAST_MODIFIED, &lm);
    if !q.contains_key("noranges") {
        rb = rb.header(header::ACCEPT_RANGES, "bytes");
    }
    if range.is_some() {
        rb = rb.header(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{size}", start, end - 1),
        );
    }
    if !q.contains_key("no_length") {
        rb = rb.header(header::CONTENT_LENGTH, end - start);
    }
    if let Some(d) = q.get("digest") {
        // Whole-file SHA-256 as Repr-Digest; `digest=bad` sends a wrong one.
        use base64::Engine as _;
        use sha2::{Digest, Sha256};
        let mut hs = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        let mut off = 0;
        while off < size {
            let n = (size - off).min(1 << 20) as usize;
            fill(seed, version, off, &mut buf[..n]);
            hs.update(&buf[..n]);
            off += n as u64;
        }
        let mut sum = hs.finalize().to_vec();
        if d == "bad" {
            sum[0] ^= 0xff;
        }
        rb = rb.header(
            "repr-digest",
            format!(
                "sha-256=:{}:",
                base64::engine::general_purpose::STANDARD.encode(sum)
            ),
        );
    }
    if let Some(d) = q.get("disposition") {
        rb = rb.header(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_str(&format!("attachment; filename=\"{d}\"")).unwrap(),
        );
    }

    let bps = q.get("throttle").and_then(|s| parse_size(s));
    let drop_after = q.get("drop_after").and_then(|s| parse_size(s));
    // Windows timers tick every ~15 ms, so a throttled chunk must take at least ~20 ms to send.
    let chunk: u64 = bps.map_or(64 * 1024, |b| (b / 50).clamp(16 * 1024, 1 << 20));
    let stream = futures_util::stream::unfold((start, 0u64), move |(pos, sent)| async move {
        if pos >= end {
            return None;
        }
        if drop_after.is_some_and(|d| sent >= d) {
            // Let the client read what was sent first; an instant reset can discard it on Windows.
            tokio::time::sleep(Duration::from_millis(100)).await;
            return Some((Err(std::io::Error::other("dropped")), (end, sent)));
        }
        let n = chunk.min(end - pos);
        let mut buf = vec![0u8; n as usize];
        fill(seed, version, pos, &mut buf);
        if let Some(bps) = bps {
            tokio::time::sleep(Duration::from_secs_f64(n as f64 / bps as f64)).await;
        }
        Some((Ok::<_, std::io::Error>(buf), (pos + n, sent + n)))
    });
    rb.body(Body::from_stream(stream)).unwrap()
}
