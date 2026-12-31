//! A real YouTube link through the real yt-dlp, FFmpeg and Deno, start to finish. Skipped unless
//! asked (it needs the internet and the three tools; FFmpeg also checks what comes out):
//!   cargo test -p buddy-core --test youtube_real -- --ignored --nocapture --test-threads=1
//! The tools are found on the PATH or in `$BUDDY_TOOLS_DATA/tools`. `BUDDY_YOUTUBE_URL` picks
//! another video (default: the first YouTube video ever, 19 seconds).
use buddy_core::media::presets::Preset;
use buddy_core::media::resolver::{media_request, Resolution};
use buddy_core::media::ytdlp::{MediaInfo, MediaSpec};
use buddy_core::*;
use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

fn url() -> String {
    std::env::var("BUDDY_YOUTUBE_URL")
        .unwrap_or_else(|_| "https://www.youtube.com/watch?v=jNQXAC9IVRw".into())
}

fn engine(dir: &Path, data: &Path) -> (EngineHandle, tokio::sync::broadcast::Receiver<Event>) {
    Engine::start(Config {
        download_dir: dir.into(),
        category_folders: false,
        data_dir: Some(
            std::env::var_os("BUDDY_TOOLS_DATA").map_or_else(|| data.into(), Into::into),
        ),
        ..Default::default()
    })
}

async fn resolve(h: &EngineHandle) -> MediaInfo {
    match h.resolve(&url(), &[], false).await.expect("resolve") {
        Resolution::Media(m) => *m,
        other => panic!("not a video: {other:?}"),
    }
}

/// One stream of a file, as FFmpeg describes it.
#[derive(Debug, Clone, PartialEq)]
struct Stream {
    kind: String,
    codec: String,
    /// The shorter side of the picture, so a vertical 1080x1920 video is 1080.
    height: u32,
    channels: u32,
}

/// Reads the "Stream #..." lines of `ffmpeg -i`, so that the test needs no ffprobe.
fn streams(file: &Path) -> Vec<Stream> {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-i"])
        .arg(file)
        .output()
        .expect("ffmpeg");
    String::from_utf8_lossy(&out.stderr)
        .lines()
        .filter(|l| l.trim_start().starts_with("Stream #"))
        .filter_map(|l| {
            let (kind, rest) = ["Video", "Audio"]
                .into_iter()
                .find_map(|k| Some((k, l.split_once(&format!(": {k}: "))?.1)))?;
            let size = rest.split([',', ' ']).find_map(|w| {
                let (w, h) = w.split_once('x')?;
                Some(w.parse::<u32>().ok()?.min(h.parse().ok()?))
            });
            let channels = match () {
                _ if rest.contains(", stereo") => 2,
                _ if rest.contains(", mono") => 1,
                _ if rest.contains(", 5.1") => 6,
                _ => 0,
            };
            Some(Stream {
                kind: kind.to_lowercase(),
                codec: rest.split([' ', ',']).next().unwrap_or_default().into(),
                height: size.unwrap_or(0),
                channels,
            })
        })
        .collect()
}

#[tokio::test]
#[ignore = "needs the internet, yt-dlp, FFmpeg and Deno"]
async fn a_youtube_link_offers_resolutions_and_audio() {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (h, _rx) = engine(dir.path(), data.path());
    let m = resolve(&h).await;
    println!("{}: {:?}", m.title, m.qualities);
    let q = &m.qualities;
    assert_eq!(q[0].preset, Preset::Best);
    assert!(q.iter().any(|x| x.preset == Preset::AudioM4a), "no M4A");
    assert!(q.iter().any(|x| x.preset == Preset::AudioMp3), "no MP3");
    let heights: Vec<u32> = q.iter().filter_map(|x| x.height).collect();
    assert!(heights.len() >= 2, "only one resolution: {heights:?}");
    assert!(
        heights.windows(2).all(|w| w[0] > w[1]),
        "not tallest first: {heights:?}"
    );
    assert!(q
        .iter()
        .filter(|x| x.height.is_some())
        .all(|x| x.size.is_some()));
}

/// What a yt-dlp started ahead saves, and how soon the preview is there. Prints the times.
#[tokio::test]
#[ignore = "needs the internet, yt-dlp, FFmpeg and Deno"]
async fn a_yt_dlp_started_ahead_answers_sooner() {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for _ in 0..3 {
        for ahead in [false, true] {
            // A new engine each time: it remembers no earlier answer.
            let (h, _rx) = engine(dir.path(), data.path());
            if ahead {
                h.warm_media();
                tokio::time::sleep(Duration::from_secs(4)).await;
            }
            let start = Instant::now();
            let p = h.preview(&url(), &[]).await.expect("preview");
            let previewed = start.elapsed();
            assert!(p.title.is_some() && p.thumbnail.is_some(), "{p:?}");
            let start = Instant::now();
            let m = resolve(&h).await;
            println!(
                "{}: lookup {:.2} s, preview {:.2} s ({} choices, {:?})",
                if ahead {
                    "started ahead"
                } else {
                    "from nothing "
                },
                start.elapsed().as_secs_f64(),
                previewed.as_secs_f64(),
                m.qualities.len(),
                p.title
            );
            h.shutdown().await;
        }
    }
}

#[tokio::test]
#[ignore = "needs the internet, yt-dlp, FFmpeg and Deno"]
async fn every_choice_downloads_what_it_says() {
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (h, mut rx) = engine(dir.path(), data.path());
    let m = resolve(&h).await;
    // The tallest, the smallest, and both audio choices.
    let tall = m
        .qualities
        .iter()
        .find(|q| q.height.is_some())
        .unwrap()
        .clone();
    let small = m
        .qualities
        .iter()
        .filter(|q| q.height.is_some())
        .last()
        .unwrap()
        .clone();
    let picks = [
        (tall.preset, tall.height),
        (small.preset, small.height),
        (Preset::AudioM4a, None),
        (Preset::AudioMp3, None),
    ];
    for (preset, height) in picks {
        let spec = MediaSpec {
            preset,
            title: Some(m.title.clone()),
            ..Default::default()
        };
        let sub = dir.path().join(format!("{preset:?}"));
        let id = h
            .add(media_request(&m.url, spec, Some(sub.clone()), vec![], None))
            .await
            .unwrap();
        let v = tokio::time::timeout(Duration::from_secs(150), async {
            loop {
                if let Ok(Event::State(v)) = rx.recv().await {
                    if v.id == id && matches!(v.state, State::Completed | State::Failed) {
                        break v;
                    }
                }
            }
        })
        .await
        .expect("timed out");
        assert_eq!(v.state, State::Completed, "{preset:?}: {:?}", v.error);
        let file = v.dir.join(&v.file_name);
        let found = streams(&file);
        println!("{preset:?}: {} -> {found:?}", v.file_name);
        let audio = found.iter().find(|s| s.kind == "audio");
        let video = found.iter().find(|s| s.kind == "video");
        match preset {
            Preset::AudioM4a => {
                assert!(v.file_name.ends_with(".m4a"), "{found:?}");
                assert!(video.is_none(), "a picture in an audio file: {found:?}");
                // YouTube's own AAC track, as it is, in stereo.
                let a = audio.expect("no audio");
                assert_eq!((a.codec.as_str(), a.channels), ("aac", 2));
            }
            Preset::AudioMp3 => {
                assert!(v.file_name.ends_with(".mp3"), "{found:?}");
                assert!(video.is_none(), "a picture in an audio file: {found:?}");
                let a = audio.expect("no audio");
                assert_eq!((a.codec.as_str(), a.channels), ("mp3", 2));
            }
            _ => {
                assert!(v.file_name.ends_with(".mp4"), "{}", v.file_name);
                let top = height.unwrap();
                let vid = video.expect("no picture");
                // At most the height asked for, and not far below it.
                assert!(
                    vid.height > 0 && vid.height <= top,
                    "{preset:?} gave {}p, wanted at most {top}p",
                    vid.height
                );
                assert!(
                    vid.height * 10 > top * 5,
                    "{preset:?} gave {}p: far below {top}p",
                    vid.height
                );
                let a = audio.expect("no sound");
                assert_eq!((a.codec.as_str(), a.channels), ("aac", 2), "{found:?}");
                if top <= 1080 {
                    assert_eq!(vid.codec, "h264", "not H.264, so not playable everywhere");
                }
            }
        }
    }
}
