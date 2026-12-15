pub mod naming;
pub mod segment;
pub mod task;
pub mod writer;
use crate::verify;

use crate::error::{BuddyError, Result};
use crate::types::ProbeInfo;
use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT_ENCODING, CONTENT_DISPOSITION, CONTENT_LENGTH,
    CONTENT_RANGE, CONTENT_TYPE, ETAG, LAST_MODIFIED, RANGE,
};
use std::time::Duration;

/// Probe client: HTTP/2 allowed.
pub fn probe_client(ua: &str) -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(ua)
        .connect_timeout(Duration::from_secs(30))
        .build()
        .unwrap()
}

/// Segment client: HTTP/1.1 only, so every worker gets its own TCP connection.
pub fn segment_client(ua: &str, connect_s: u64, read_s: u64) -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(ua)
        .http1_only()
        .connect_timeout(Duration::from_secs(connect_s))
        .read_timeout(Duration::from_secs(read_s))
        .pool_max_idle_per_host(0)
        .build()
        .unwrap()
}

pub fn header_map(pairs: &[(String, String)]) -> HeaderMap {
    let mut m = HeaderMap::new();
    for (k, v) in pairs {
        if let (Ok(k), Ok(v)) = (
            HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(v),
        ) {
            m.insert(k, v);
        }
    }
    m
}

fn hv(h: &HeaderMap, k: reqwest::header::HeaderName) -> Option<String> {
    h.get(k).and_then(|v| v.to_str().ok()).map(str::to_string)
}

pub fn check_url(url: &str) -> Result<url::Url> {
    let u = url::Url::parse(url.trim()).map_err(|_| BuddyError::InvalidUrl(url.into()))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(BuddyError::InvalidUrl(url.into()));
    }
    Ok(u)
}

/// Learns size, name and range support with `GET Range: bytes=0-0` (some servers lie to HEAD).
pub async fn probe(client: &reqwest::Client, url: &str, headers: &HeaderMap) -> Result<ProbeInfo> {
    let u = check_url(url)?;
    let resp = client
        .get(u)
        .headers(headers.clone())
        .header(RANGE, "bytes=0-0")
        .header(ACCEPT_ENCODING, "identity")
        .send()
        .await?;
    let st = resp.status();
    let h = resp.headers().clone();
    let final_url = resp.url().to_string();
    let (size, ranges) = if st.as_u16() == 206 {
        let total = hv(&h, CONTENT_RANGE)
            .and_then(|c| c.rsplit('/').next().and_then(|t| t.parse::<u64>().ok()));
        (total, total.is_some())
    } else if st.as_u16() == 416 {
        (Some(0), false) // empty file
    } else if st.is_success() {
        (hv(&h, CONTENT_LENGTH).and_then(|l| l.parse().ok()), false)
    } else {
        return Err(status_error(st.as_u16(), &h));
    };
    drop(resp); // drop the body immediately
    let mime = hv(&h, CONTENT_TYPE).map(|m| m.split(';').next().unwrap_or("").trim().to_string());
    let disposition_name = hv(&h, CONTENT_DISPOSITION).and_then(|d| naming::disposition_name(&d));
    let mut info = ProbeInfo {
        final_url,
        size,
        ranges,
        etag: hv(&h, ETAG),
        last_modified: hv(&h, LAST_MODIFIED),
        mime,
        disposition_name,
        suggested_name: String::new(),
        base_name: String::new(),
        digest: verify::parse_server_digest(&h),
    };
    info.suggested_name = naming::pick_name(&info, url);
    info.base_name = info.suggested_name.clone();
    Ok(info)
}

/// 429 (or 503 with Retry-After) becomes `Throttled`; everything else `Http`.
pub fn status_error(code: u16, h: &HeaderMap) -> BuddyError {
    let ra = h
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    if code == 429 || (code == 503 && ra.is_some()) {
        BuddyError::Throttled {
            code,
            retry_after: ra,
        }
    } else {
        BuddyError::Http(code)
    }
}
