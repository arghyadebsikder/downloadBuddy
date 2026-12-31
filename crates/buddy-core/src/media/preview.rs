//! A title and picture for a link, long before yt-dlp has answered: the site's oEmbed answer
//! where it has one, else the page's own tags. Only the link's own site is asked.
use super::sites::{self, LinkClass, Site};
use crate::error::{BuddyError, Result};
use crate::http;
use futures_util::StreamExt;
use reqwest::header::{ACCEPT, ACCEPT_ENCODING, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;
use url::Url;

/// All None when the page has nothing to show.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub title: Option<String>,
    pub uploader: Option<String>,
    /// Always an https link.
    pub thumbnail: Option<String>,
}

/// All a preview may take: after this the window does without it.
const BUDGET: Duration = Duration::from_secs(5);
/// The most of a page that is read while looking for the end of its head.
const MOST: usize = 512 * 1024;

/// Titles of login walls, block pages and bare site names: they say nothing about the video.
const NOTHING: [&str; 23] = [
    "- youtube",
    "youtube",
    "facebook",
    "log into facebook",
    "log in to facebook",
    "log in or sign up to view",
    "instagram",
    "login • instagram",
    "tiktok",
    "tiktok - make your day",
    "x",
    "twitter",
    "vimeo",
    "dailymotion",
    "twitch",
    "reddit",
    "reddit - the heart of the internet",
    "soundcloud",
    "log in",
    "login",
    "error",
    "blocked",
    "just a moment...",
];

/// The client previews are fetched with: the engine's proxy and User-Agent, and no redirect to
/// another site.
pub(crate) fn client(ua: &str) -> reqwest::Client {
    http::with_proxy(reqwest::Client::builder())
        .user_agent(ua)
        .redirect(reqwest::redirect::Policy::custom(|a| {
            if a.previous().len() < 6 && same_site(&a.previous()[0], a.url()) {
                a.follow()
            } else {
                a.stop()
            }
        }))
        .build()
        .unwrap()
}

fn same_site(from: &Url, to: &Url) -> bool {
    if from.scheme() == "https" && to.scheme() != "https" {
        return false;
    }
    let (Some(a), Some(b)) = (from.host_str(), to.host_str()) else {
        return false;
    };
    // youtu.be to youtube.com, fb.watch to facebook.com.
    if let (Some(x), Some(y)) = (sites::site_of(a), sites::site_of(b)) {
        return x == y;
    }
    fn bare(h: &str) -> &str {
        h.strip_prefix("www.")
            .or_else(|| h.strip_prefix("m."))
            .unwrap_or(h)
    }
    let below =
        |x: &str, y: &str| y.contains('.') && x.strip_suffix(y).is_some_and(|r| r.ends_with('.'));
    let (a, b) = (bare(a), bare(b));
    a == b || below(a, b) || below(b, a)
}

pub(crate) async fn fetch(
    client: &reqwest::Client,
    url: &str,
    headers: &[(String, String)],
) -> Result<Preview> {
    let u = http::check_url(url)?;
    tokio::time::timeout(BUDGET, look(client, u, headers))
        .await
        .map_err(|_| BuddyError::Timeout)?
}

async fn look(client: &reqwest::Client, u: Url, headers: &[(String, String)]) -> Result<Preview> {
    let site = u
        .host_str()
        .and_then(sites::site_of)
        .filter(|_| sites::classify(u.as_str()) != LinkClass::Other);
    if let Some(endpoint) = site.and_then(oembed) {
        let found = ask_oembed(client, endpoint, &u, site).await?;
        if found != Preview::default() {
            return Ok(found);
        }
    }
    read_page(client, u, site, headers).await
}

fn oembed(site: Site) -> Option<&'static str> {
    Some(match site {
        Site::YouTube => "https://www.youtube.com/oembed?format=json",
        Site::Vimeo => "https://vimeo.com/api/oembed.json",
        Site::TikTok => "https://www.tiktok.com/oembed",
        Site::Dailymotion => "https://www.dailymotion.com/services/oembed?format=json",
        Site::SoundCloud => "https://soundcloud.com/oembed?format=json",
        Site::Reddit => "https://www.reddit.com/oembed",
        _ => return None,
    })
}

/// Sends the link and nothing about the person: no cookies, no referrer.
async fn ask_oembed(
    client: &reqwest::Client,
    endpoint: &str,
    link: &Url,
    site: Option<Site>,
) -> Result<Preview> {
    let mut ask = http::check_url(endpoint)?;
    ask.query_pairs_mut().append_pair("url", link.as_str());
    let r = client.get(ask).send().await?;
    if !r.status().is_success() {
        return Ok(Preview::default());
    }
    Ok(parse_oembed(&read_start(r, |_| false).await?, site))
}

fn parse_oembed(body: &[u8], site: Option<Site>) -> Preview {
    let v: Value = serde_json::from_slice(body).unwrap_or_default();
    let text = |k: &str| v.get(k).and_then(Value::as_str);
    Preview {
        title: text("title").and_then(|t| clean_title(t, site)),
        uploader: text("author_name")
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from),
        thumbnail: text("thumbnail_url").and_then(|t| https(t, None)),
    }
}

async fn read_page(
    client: &reqwest::Client,
    u: Url,
    site: Option<Site>,
    headers: &[(String, String)],
) -> Result<Preview> {
    let r = client
        .get(u)
        .header(ACCEPT, "text/html,application/xhtml+xml;q=0.9,*/*;q=0.8")
        .header(ACCEPT_ENCODING, "identity")
        .headers(http::header_map(headers))
        .send()
        .await?;
    let html = r
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_none_or(|t| t.to_ascii_lowercase().contains("html"));
    if !r.status().is_success() || !html {
        return Ok(Preview::default()); // the body is dropped unread
    }
    let at = r.url().clone();
    let body = read_start(r, |new| {
        new.windows(6).any(|w| w.eq_ignore_ascii_case(b"</head"))
    })
    .await?;
    Ok(parse_page(&String::from_utf8_lossy(&body), &at, site))
}

/// The start of a body: up to `MOST` bytes, or until `enough` sees what it waits for.
async fn read_start(r: reqwest::Response, enough: impl Fn(&[u8]) -> bool) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    let mut stream = r.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let seen = body.len().saturating_sub(6); // the mark may be split between two pieces
        body.extend_from_slice(&chunk?);
        if body.len() >= MOST || enough(&body[seen..]) {
            break;
        }
    }
    body.truncate(MOST);
    Ok(body)
}

fn parse_page(html: &str, at: &Url, site: Option<Site>) -> Preview {
    let t = tags(html);
    let title = |raw: Option<&str>| -> Option<String> { clean_title(&decode(raw?), site) };
    Preview {
        title: title(t.og_title).or_else(|| title(t.title)),
        uploader: None,
        thumbnail: t.og_image.and_then(|i| https(&decode(i), Some(at))),
    }
}

fn https(link: &str, base: Option<&Url>) -> Option<String> {
    let u = Url::options().base_url(base).parse(link.trim()).ok()?;
    (u.scheme() == "https").then(|| u.to_string())
}

#[derive(Default)]
struct Tags<'a> {
    og_title: Option<&'a str>,
    og_image: Option<&'a str>,
    title: Option<&'a str>,
}

/// Walks the head of a page, stepping over comments, scripts and styles.
fn tags(html: &str) -> Tags<'_> {
    // Same length as `html`, so positions in one fit the other.
    let low = html.to_ascii_lowercase();
    let after = |from: usize, mark: &str| low[from..].find(mark).map_or(low.len(), |i| from + i);
    let mut out = Tags::default();
    let mut i = 0;
    while let Some(at) = low[i..].find('<').map(|p| i + p) {
        let rest = &low[at + 1..];
        // Is this the tag `name`, not one that merely starts with it (<metadata>)?
        let is = |name: &str| {
            rest.strip_prefix(name)
                .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric()))
        };
        i = at + 1;
        if rest.starts_with("!--") {
            i = after(at + 4, "-->");
        } else if is("script") {
            i = after(i, "</script");
        } else if is("style") {
            i = after(i, "</style");
        } else if rest.starts_with("/head") {
            break;
        } else if is("meta") {
            let (attrs, len) = attributes(&html[at + 5..]);
            i = at + 5 + len;
            let get = |k: &str| attrs.iter().find(|a| a.0 == k).map(|a| a.1);
            let slot = match get("property").or_else(|| get("name")) {
                Some("og:title") => &mut out.og_title,
                Some("og:image") => &mut out.og_image,
                _ => continue,
            };
            *slot = slot.or_else(|| get("content").filter(|c| !c.is_empty()));
        } else if is("title") {
            let start = after(at, ">") + 1;
            if start >= low.len() {
                break; // never closed: nothing after it can be a tag
            }
            let end = after(start, "</title");
            out.title = out.title.or(Some(&html[start..end]));
            i = end;
        }
    }
    out
}

/// The attributes of a tag (names in lower case), and how many bytes up to and with its `>`.
fn attributes(s: &str) -> (Vec<(String, &str)>, usize) {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    let skip = |mut i: usize, what: fn(u8) -> bool| {
        while i < b.len() && what(b[i]) {
            i += 1;
        }
        i
    };
    while i < b.len() {
        i = skip(i, |c| c.is_ascii_whitespace() || c == b'/');
        if i >= b.len() || b[i] == b'>' {
            break;
        }
        let start = i;
        i = skip(i, |c| {
            !c.is_ascii_whitespace() && !matches!(c, b'=' | b'>' | b'/')
        });
        if i == start {
            i += 1;
            continue;
        }
        let name = s[start..i].to_ascii_lowercase();
        i = skip(i, |c| c.is_ascii_whitespace());
        let mut value = "";
        if b.get(i) == Some(&b'=') {
            i = skip(i + 1, |c| c.is_ascii_whitespace());
            match b.get(i) {
                Some(&q @ (b'"' | b'\'')) => {
                    let from = i + 1;
                    i = from;
                    while i < b.len() && b[i] != q {
                        i += 1;
                    }
                    value = &s[from..i];
                    i = (i + 1).min(b.len());
                }
                _ => {
                    let from = i;
                    i = skip(i, |c| !c.is_ascii_whitespace() && c != b'>');
                    value = &s[from..i];
                }
            }
        }
        out.push((name, value));
    }
    (out, (i + 1).min(b.len()))
}

/// HTML character references, the named ones titles really use and all numbered ones.
fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let found = rest
            .bytes()
            .take(12)
            .position(|c| c == b';')
            .and_then(|end| Some((entity(&rest[1..end])?, end)));
        match found {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let code = match n.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => n.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "hellip" => '\u{2026}',
        "mdash" => '\u{2014}',
        "ndash" => '\u{2013}',
        "middot" => '\u{b7}',
        "bull" => '\u{2022}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201c}',
        "rdquo" => '\u{201d}',
        "laquo" => '\u{ab}',
        "raquo" => '\u{bb}',
        "copy" => '\u{a9}',
        "reg" => '\u{ae}',
        "trade" => '\u{2122}',
        _ => return None,
    })
}

/// Facebook starts its titles with "65K views · 1.2K reactions | ".
fn without_counts(title: &str) -> &str {
    const WHAT: [&str; 10] = [
        "view",
        "views",
        "reaction",
        "reactions",
        "comment",
        "comments",
        "share",
        "shares",
        "like",
        "likes",
    ];
    let Some((head, rest)) = title.split_once(" | ") else {
        return title;
    };
    let count = |part: &str| {
        let mut words = part.split_whitespace();
        matches!(
            (words.next(), words.next(), words.next()),
            (Some(n), Some(w), None)
                if n.starts_with(|c: char| c.is_ascii_digit())
                    && WHAT.contains(&w.to_ascii_lowercase().as_str())
        )
    };
    if head.split('\u{b7}').all(count) {
        rest
    } else {
        title
    }
}

fn clean_title(raw: &str, site: Option<Site>) -> Option<String> {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut t = text.as_str();
    if site == Some(Site::Facebook) {
        t = without_counts(t);
    }
    let tail = match site {
        Some(Site::YouTube) => " - YouTube",
        Some(Site::Facebook) => " | Facebook",
        Some(Site::TikTok) => " | TikTok",
        Some(Site::Twitter) => " / X",
        Some(Site::Vimeo) => " on Vimeo",
        Some(Site::Twitch) => " - Twitch",
        _ => "",
    };
    t = t.strip_suffix(tail).unwrap_or(t).trim();
    if t.is_empty() || (site.is_some() && NOTHING.contains(&t.to_lowercase().as_str())) {
        return None;
    }
    Some(t.chars().take(300).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(html: &str, site: Option<Site>) -> Preview {
        parse_page(
            html,
            &Url::parse("https://example.com/videos/1").unwrap(),
            site,
        )
    }

    #[test]
    fn og_tags_win_over_the_title() {
        let p = page(
            r#"<!DOCTYPE html><html><head>
            <!-- <meta property="og:title" content="in a comment"> -->
            <script>var s = '<meta property="og:title" content="in a script">';</script>
            <style>a::after { content: "<title>no</title>" }</style>
            <metadata property="og:title" content="not meta"></metadata>
            <title>The plain title</title>
            <META CONTENT='Tom &amp; Jerry&#39;s &#x1F600; day &hellip;' Property="og:title" />
            <meta name=og:image content="https://img.example/a.jpg?x=1&amp;y=2">
            <meta property="og:image" content="https://img.example/second.jpg">
            </head><body></body></html>"#,
            None,
        );
        assert_eq!(
            p.title.as_deref(),
            Some("Tom & Jerry's \u{1F600} day \u{2026}")
        );
        assert_eq!(
            p.thumbnail.as_deref(),
            Some("https://img.example/a.jpg?x=1&y=2")
        );
    }

    #[test]
    fn the_title_tag_is_the_fallback_and_only_https_pictures_are_kept() {
        let p = page(
            "<head><title>\n  A   video &ndash; here </title>\
             <meta property='og:image' content='http://img.example/a.jpg'></head>",
            None,
        );
        assert_eq!(p.title.as_deref(), Some("A video \u{2013} here"));
        assert_eq!(p.thumbnail, None);
        // A picture given relative to an https page is https too.
        let p = page("<meta property=og:image content=/t.jpg>", None);
        assert_eq!(p.thumbnail.as_deref(), Some("https://example.com/t.jpg"));
    }

    #[test]
    fn nothing_after_the_head_is_read() {
        let p = page(
            "<head></head><body><meta property='og:title' content='late'><title>late</title>",
            None,
        );
        assert_eq!(p, Preview::default());
    }

    #[test]
    fn broken_html_does_no_harm() {
        for html in [
            "",
            "<",
            "<meta",
            "<meta property=\"og:title\" content=\"unclosed",
            "<title",
            "<title>",
            "<!--",
            "<script>",
            "<meta = = / 'é'>é<title>é",
            "&#xFFFFFFFF; & &; &é;",
        ] {
            page(html, None);
        }
        assert_eq!(
            decode("&#xFFFFFFFF; &unknown; &é; a&"),
            "&#xFFFFFFFF; &unknown; &é; a&"
        );
    }

    /// The time limit of a preview can't interrupt parsing, so no page may make it slow.
    #[test]
    fn a_page_of_unfinished_tags_is_read_in_one_pass() {
        for tag in ["<title", "<meta ", "<script", "<style", "<!--", "</"] {
            let html = tag.repeat(MOST / tag.len());
            let start = std::time::Instant::now();
            page(&html, None);
            let took = start.elapsed();
            assert!(took < Duration::from_millis(600), "{tag}: {took:?}");
        }
    }

    #[test]
    fn titles_lose_what_is_not_the_title() {
        let clean = |t: &str, s: Site| clean_title(t, Some(s));
        let fb = Site::Facebook;
        assert_eq!(
            clean("65K views · 1.2K reactions | Moon landing | NASA", fb).as_deref(),
            Some("Moon landing | NASA")
        );
        assert_eq!(
            clean("1 view | A clip | Facebook", fb).as_deref(),
            Some("A clip")
        );
        assert_eq!(
            clean("10 minutes | workout", fb).as_deref(),
            Some("10 minutes | workout")
        );
        assert_eq!(clean("2024 | recap", fb).as_deref(), Some("2024 | recap"));
        // Only Facebook writes them.
        assert_eq!(
            clean("65K views | x", Site::Vimeo).as_deref(),
            Some("65K views | x")
        );
        assert_eq!(
            clean("Me at the zoo - YouTube", Site::YouTube).as_deref(),
            Some("Me at the zoo")
        );
        for (t, s) in [
            ("- YouTube", Site::YouTube),
            ("Log into Facebook", fb),
            ("Facebook", fb),
            ("Instagram", Site::Instagram),
        ] {
            assert_eq!(clean(t, s), None, "{t}");
        }
        assert_eq!(clean_title("Error", None).as_deref(), Some("Error"));
        assert_eq!(clean_title("   ", None), None);
        assert_eq!(
            clean_title(&"é".repeat(1000), None)
                .unwrap()
                .chars()
                .count(),
            300
        );
    }

    #[test]
    fn oembed_answers() {
        let p = parse_oembed(
            br#"{"title":"Me at the zoo","author_name":"jawed",
                 "thumbnail_url":"https://i.ytimg.com/vi/jNQXAC9IVRw/hqdefault.jpg"}"#,
            Some(Site::YouTube),
        );
        assert_eq!(p.title.as_deref(), Some("Me at the zoo"));
        assert_eq!(p.uploader.as_deref(), Some("jawed"));
        assert!(p.thumbnail.unwrap().starts_with("https://i.ytimg.com/"));
        let p = parse_oembed(br#"{"title":"","thumbnail_url":"http://x/y.jpg"}"#, None);
        assert_eq!(p, Preview::default());
        assert_eq!(parse_oembed(b"Not Found", None), Preview::default());
    }

    #[test]
    fn redirects_stay_on_the_site() {
        let same = |a: &str, b: &str| same_site(&Url::parse(a).unwrap(), &Url::parse(b).unwrap());
        assert!(same(
            "https://youtu.be/a",
            "https://www.youtube.com/watch?v=a"
        ));
        assert!(same(
            "https://fb.watch/a",
            "https://www.facebook.com/watch?v=1"
        ));
        assert!(same("https://example.com/a", "https://www.example.com/a"));
        assert!(same("http://example.com/a", "https://m.example.com/a"));
        assert!(same("https://news.example.com/a", "https://example.com/a"));
        assert!(!same("https://example.com/a", "https://login.other.com/a"));
        assert!(!same("https://example.com/a", "https://notexample.com/a"));
        assert!(!same("https://example.com/a", "http://example.com/a"));
        assert!(!same(
            "https://youtube.com/a",
            "https://consent.google.com/a"
        ));
        assert!(!same("http://127.0.0.1/a", "http://localhost/a"));
    }
}
