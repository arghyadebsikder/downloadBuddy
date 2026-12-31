//! Which links lead to a video site, from the address alone (no network): the apps then open the
//! video window at once, and the lookup skips asking the server what the link is.
use crate::category::category_for;
use crate::types::Category;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkClass {
    /// A page that is one video on a known video site.
    Video,
    /// Another page on a known video site: a playlist, channel, profile, search, home.
    VideoSite,
    /// Everything else, direct files included.
    Other,
}

impl LinkClass {
    /// The same word as in JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            LinkClass::Video => "video",
            LinkClass::VideoSite => "videoSite",
            LinkClass::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Site {
    YouTube,
    Facebook,
    Instagram,
    TikTok,
    Twitter,
    Vimeo,
    Dailymotion,
    Twitch,
    Reddit,
    SoundCloud,
}

const SITES: [(&str, Site); 16] = [
    ("youtube.com", Site::YouTube),
    ("youtube-nocookie.com", Site::YouTube),
    ("youtu.be", Site::YouTube),
    ("facebook.com", Site::Facebook),
    ("fb.watch", Site::Facebook),
    ("instagram.com", Site::Instagram),
    ("tiktok.com", Site::TikTok),
    ("twitter.com", Site::Twitter),
    ("x.com", Site::Twitter),
    ("vimeo.com", Site::Vimeo),
    ("dailymotion.com", Site::Dailymotion),
    ("dai.ly", Site::Dailymotion),
    ("twitch.tv", Site::Twitch),
    ("reddit.com", Site::Reddit),
    ("v.redd.it", Site::Reddit),
    ("soundcloud.com", Site::SoundCloud),
];

/// `host` is `domain` or a subdomain of it (never just a name that ends the same way).
fn under(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

pub(crate) fn site_of(host: &str) -> Option<Site> {
    let host = host.trim_end_matches('.');
    SITES.iter().find(|(d, _)| under(host, d)).map(|(_, s)| *s)
}

pub fn classify(url: &str) -> LinkClass {
    let Ok(u) = crate::http::check_url(url) else {
        return LinkClass::Other;
    };
    let Some(host) = u.host_str().map(|h| h.trim_end_matches('.')) else {
        return LinkClass::Other;
    };
    let Some(site) = site_of(host) else {
        return LinkClass::Other;
    };
    let path: Vec<&str> = u
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).collect())
        .unwrap_or_default();
    if serves_files(site, host) || path.last().is_some_and(|p| is_file(p)) {
        LinkClass::Other
    } else if one_video(site, host, &path, &u) {
        LinkClass::Video
    } else {
        LinkClass::VideoSite
    }
}

/// Hosts of a site that hand out media itself rather than pages.
fn serves_files(site: Site, host: &str) -> bool {
    let first = host.split('.').next().unwrap_or_default();
    match site {
        // v16-webapp.tiktok.com and the like (vm. and vt. are short links to pages).
        Site::TikTok => {
            let mut c = first.chars();
            c.next() == Some('v') && c.next().is_some_and(|d| d.is_ascii_digit())
        }
        Site::Facebook | Site::Instagram => first == "lookaside",
        _ => false,
    }
}

/// The name ends like a file one downloads as it is. Page endings (.php, .html) and names with a
/// dot in them ("john.doe") don't count.
fn is_file(name: &str) -> bool {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    category_for(name, None) != Category::Other
        || matches!(
            ext.as_str(),
            "m3u8" | "mpd" | "torrent" | "json" | "xml" | "bin" | "img" | "msix" | "zst" | "3gp"
        )
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Is this address the page of one video?
fn one_video(site: Site, host: &str, p: &[&str], u: &url::Url) -> bool {
    let query = |k: &str| u.query_pairs().any(|(q, v)| q == k && !v.is_empty());
    match site {
        Site::YouTube if under(host, "youtu.be") => p.len() == 1,
        Site::YouTube => match p {
            ["watch"] => query("v"),
            ["shorts" | "live" | "embed" | "v" | "e" | "clip", id, ..] => *id != "videoseries",
            _ => false,
        },
        Site::Facebook if under(host, "fb.watch") => p.len() == 1,
        Site::Facebook => match p {
            ["watch"] | ["watch", "live"] | ["video.php"] | ["watch.php"] => query("v"),
            ["reel", _] | ["share", "v" | "r", _] => true,
            // /page/videos/123, /page/videos/a-title/123, /groups/g/videos/123
            [.., last] => p.len() >= 3 && p[..p.len() - 1].contains(&"videos") && digits(last),
            [] => false,
        },
        // A /p/ post can be photos, so it waits for the lookup.
        Site::Instagram => matches!(p, ["reel" | "reels" | "tv", _] | [_, "reel" | "tv", _]),
        Site::TikTok if host == "vm.tiktok.com" || host == "vt.tiktok.com" => p.len() == 1,
        Site::TikTok => match p {
            [user, "video", id] => user.starts_with('@') && digits(id),
            ["t", _] => true,
            ["embed", id] | ["embed", "v2", id] => digits(id),
            _ => false,
        },
        Site::Twitter => match p {
            [_, "status" | "statuses", id] | ["i", "web", "status", id] => digits(id),
            [_, "status", id, "video", _] => digits(id),
            _ => false,
        },
        Site::Vimeo if host == "player.vimeo.com" => {
            matches!(p, ["video", id] if digits(id))
        }
        Site::Vimeo => match p {
            [id] | ["video", id] => digits(id),
            ["channels" | "groups" | "album" | "showcase", _, .., id] => digits(id),
            // An unlisted video: /123456/abcdef
            [id, _] => digits(id),
            _ => false,
        },
        Site::Dailymotion if under(host, "dai.ly") => p.len() == 1,
        Site::Dailymotion => matches!(p, ["video", _] | ["embed", "video", _]) || query("video"),
        Site::Twitch if host == "clips.twitch.tv" => {
            matches!(p, [slug] if *slug != "embed") || query("clip")
        }
        Site::Twitch if host == "player.twitch.tv" => query("video") || query("clip"),
        Site::Twitch => match p {
            ["videos", id] | [_, "video" | "v", id] => digits(id),
            [_, "clip", _] => true,
            _ => false,
        },
        Site::Reddit if under(host, "v.redd.it") => !p.is_empty(),
        Site::Reddit => matches!(
            p,
            ["r" | "user" | "u", _, "comments", _, ..]
                | ["r" | "user" | "u", _, "s", _]
                | ["comments", _, ..]
                | ["video", _]
        ),
        // A short link can lead to a set as well as a track.
        Site::SoundCloud if host == "on.soundcloud.com" => false,
        Site::SoundCloud => {
            let track = |user: &str, name: &str| {
                !matches!(
                    user,
                    "discover" | "search" | "charts" | "you" | "stream" | "tags" | "pages"
                ) && !matches!(
                    name,
                    "tracks"
                        | "sets"
                        | "likes"
                        | "albums"
                        | "reposts"
                        | "popular-tracks"
                        | "spotlight"
                        | "followers"
                        | "following"
                        | "comments"
                )
            };
            match p {
                [user, name] => track(user, name),
                // A private track shared by its secret link.
                [user, name, secret] => secret.starts_with("s-") && track(user, name),
                _ => false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(want: LinkClass, urls: &[&str]) {
        for u in urls {
            assert_eq!(classify(u), want, "{u}");
        }
    }

    #[test]
    fn single_video_pages() {
        check(
            LinkClass::Video,
            &[
                "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
                "http://youtube.com/watch?v=aqz&list=PL1&t=5",
                "https://m.youtube.com/watch?v=aqz",
                "https://music.youtube.com/watch?v=aqz",
                "https://WWW.YOUTUBE.COM./watch?v=aqz",
                "https://www.youtube.com/shorts/abc123",
                "https://www.youtube.com/live/abc123?feature=share",
                "https://www.youtube-nocookie.com/embed/abc123",
                "https://youtu.be/abc123?t=1",
                "https://www.facebook.com/watch/?v=10153231379946729",
                "https://www.facebook.com/watch?v=1",
                "https://www.facebook.com/NASA/videos/10155/",
                "https://www.facebook.com/NASA/videos/a-title/10155",
                "https://www.facebook.com/groups/77/videos/10155",
                "https://m.facebook.com/reel/123",
                "https://web.facebook.com/share/v/1AbC/",
                "https://www.facebook.com/video.php?v=123",
                "https://fb.watch/abcDEF/",
                "https://www.instagram.com/reel/C0abc/",
                "https://www.instagram.com/some.name/reel/C0abc/",
                "https://www.instagram.com/tv/C0abc/",
                "https://www.tiktok.com/@some.name/video/7123456789",
                "https://vm.tiktok.com/ZMabc/",
                "https://www.tiktok.com/t/ZTabc/",
                "https://twitter.com/nasa/status/12345",
                "https://x.com/nasa/status/12345/video/1",
                "https://x.com/i/status/12345",
                "https://vimeo.com/76979871",
                "https://vimeo.com/76979871/abcdef12",
                "https://vimeo.com/channels/staffpicks/76979871",
                "https://player.vimeo.com/video/76979871",
                "https://www.dailymotion.com/video/x7tgad0",
                "https://geo.dailymotion.com/player.html?video=x7tgad0",
                "https://dai.ly/x7tgad0",
                "https://www.twitch.tv/videos/123456",
                "https://www.twitch.tv/somebody/clip/FunnySlug",
                "https://clips.twitch.tv/FunnySlug",
                "https://www.reddit.com/r/videos/comments/abc/a_title/",
                "https://old.reddit.com/r/videos/comments/abc/",
                "https://www.reddit.com/r/videos/s/AbCd",
                "https://v.redd.it/abc123",
                "https://soundcloud.com/artist/a-track",
                "https://m.soundcloud.com/artist/a-track",
                "https://soundcloud.com/artist/a-track/s-Secret",
            ],
        );
    }

    #[test]
    fn other_pages_of_video_sites() {
        check(
            LinkClass::VideoSite,
            &[
                "https://www.youtube.com/",
                "https://youtube.com",
                "https://www.youtube.com/watch",
                "https://www.youtube.com/playlist?list=PL1",
                "https://www.youtube.com/embed/videoseries?list=PL1",
                "https://www.youtube.com/@somebody",
                "https://www.youtube.com/@somebody/live",
                "https://www.youtube.com/channel/UC123",
                "https://www.youtube.com/results?search_query=cats",
                "https://www.facebook.com/NASA",
                "https://www.facebook.com/john.doe",
                "https://www.facebook.com/NASA/videos",
                "https://www.facebook.com/watch/",
                "https://www.facebook.com/story.php?story_fbid=1&id=2",
                "https://www.instagram.com/some.name/",
                "https://www.instagram.com/p/C0abc/",
                "https://www.instagram.com/reels/audio/123/",
                "https://www.tiktok.com/@some.name",
                "https://www.tiktok.com/@some.name/photo/7123",
                "https://x.com/nasa",
                "https://x.com/nasa/status/12345/photo/1",
                "https://vimeo.com/somebody",
                "https://vimeo.com/showcase/123",
                "https://www.dailymotion.com/playlist/x1",
                "https://www.twitch.tv/somebody",
                "https://www.twitch.tv/somebody/videos",
                "https://www.reddit.com/r/videos/",
                "https://soundcloud.com/artist",
                "https://soundcloud.com/artist/sets/mix",
                "https://soundcloud.com/artist/likes",
                "https://on.soundcloud.com/AbCd",
            ],
        );
    }

    #[test]
    fn everything_else_including_look_alikes() {
        check(
            LinkClass::Other,
            &[
                "https://notyoutube.com/watch?v=1",
                "https://youtube.com.evil.example/watch?v=1",
                "https://youtube.com@evil.example/watch?v=1",
                "https://evil.example/youtube.com/watch?v=1",
                "https://evil.example/?u=https://youtu.be/abc",
                "https://myx.com/a/status/1",
                "https://fakefacebook.com/watch?v=1",
                "https://redd.it/abc",
                "https://i.redd.it/abc.jpg",
                "https://preview.redd.it/abc",
                "https://video.twimg.com/ext_tw_video/1/pu/vid/720x1280/a.mp4",
                "https://rr1---sn-abc.googlevideo.com/videoplayback?expire=1",
                "https://v16-webapp-prime.tiktok.com/video/tos/a/b/",
                "https://lookaside.facebook.com/assets/1",
                "https://v.redd.it/abc/DASH_720.mp4",
                "https://v.redd.it/abc/HLSPlaylist.m3u8",
                "https://www.youtube.com/s/player/base.json",
                "https://vimeo.com/files/setup.ZIP",
                "https://example.com/video.mp4",
                "ftp://youtube.com/watch?v=1",
                "magnet:?xt=urn:btih:ab",
                "youtube.com/watch?v=1",
                "",
            ],
        );
    }

    #[test]
    fn the_words_match_the_json() {
        for c in [LinkClass::Video, LinkClass::VideoSite, LinkClass::Other] {
            assert_eq!(serde_json::to_value(c).unwrap(), c.as_str());
        }
    }
}
