//! The whole engine with the real yt-dlp and FFmpeg, against local test media. Skipped unless asked:
//!   BUDDY_TOOLS_DATA=<folder with tools/> BUDDY_MEDIA_URL=http://127.0.0.1:8097 \
//!     cargo test -p buddy-core --test media_real -- --ignored --nocapture --test-threads=1
//! The media server serves dash/manifest.mpd, hls/master.m3u8, page.html (made with FFmpeg), and
//! for the live test live/index.m3u8: a playlist that keeps growing and never ends.
use buddy_core::media::presets::Preset;
use buddy_core::media::resolver::{media_request, stream_request, Resolution};
use buddy_core::media::ytdlp::MediaSpec;
use buddy_core::stream::StreamSpec;
use buddy_core::*;
use std::{path::PathBuf, time::Duration};

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("set {k}"))
}

/// Runs one download to the end; returns the view and FFmpeg's description of the file.
async fn run(mut req: AddRequest, name: Option<&str>) -> (DownloadView, String, u64) {
    let data = PathBuf::from(env("BUDDY_TOOLS_DATA"));
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config {
        download_dir: dir.path().into(),
        category_folders: false,
        data_dir: Some(data.clone()),
        ..Default::default()
    };
    let (h, mut rx) = Engine::start(cfg);
    if let Some(n) = name {
        req.file_name = Some(n.into());
    }
    let id = h.add(req).await.unwrap();
    let v = tokio::time::timeout(Duration::from_secs(90), async {
        loop {
            match rx.recv().await {
                Ok(Event::State(v))
                    if v.id == id && matches!(v.state, State::Completed | State::Failed) =>
                {
                    break v
                }
                _ => {}
            }
        }
    })
    .await
    .expect("timed out");
    assert_eq!(v.state, State::Completed, "{:?}", v.error);
    if let Some(n) = name {
        assert_eq!(v.file_name, n);
    }
    let file = v.dir.join(&v.file_name);
    let out = std::process::Command::new(data.join("tools").join("ffmpeg"))
        .arg("-hide_banner")
        .arg("-i")
        .arg(&file)
        .output()
        .unwrap();
    let size = std::fs::metadata(&file).unwrap().len();
    let info = String::from_utf8_lossy(&out.stderr).into_owned();
    println!("{} ({size} bytes)\n{info}", v.file_name);
    h.remove(vec![id], false).unwrap();
    (v, info, size)
}

fn assert_av(info: &str) {
    assert!(info.contains("Video: h264"), "no video");
    assert!(info.contains("Audio: aac"), "no audio");
    assert!(info.contains("Duration: 00:00:06"), "wrong duration");
}

#[tokio::test]
#[ignore = "needs the helper tools and a media server"]
async fn dash_video_and_audio_are_joined() {
    let url = format!("{}/dash/manifest.mpd", env("BUDDY_MEDIA_URL"));
    let (_, info, _) = run(
        stream_request(&url, StreamSpec::default(), None, vec![], None),
        Some("joined.mp4"),
    )
    .await;
    assert_av(&info);
}

#[tokio::test]
#[ignore = "needs the helper tools and a media server"]
async fn hls_separate_audio_is_joined() {
    let url = format!("{}/hls/master.m3u8", env("BUDDY_MEDIA_URL"));
    let (_, info, _) = run(
        stream_request(&url, StreamSpec::default(), None, vec![], None),
        Some("joined.mp4"),
    )
    .await;
    assert_av(&info);
}

#[tokio::test]
#[ignore = "needs the helper tools and a media server"]
async fn page_video_through_yt_dlp() {
    let url = format!("{}/page.html", env("BUDDY_MEDIA_URL"));
    let data = PathBuf::from(env("BUDDY_TOOLS_DATA"));
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = Engine::start(Config {
        download_dir: dir.path().into(),
        category_folders: false,
        data_dir: Some(data),
        ..Default::default()
    });
    let r = h
        .resolve(&url, &[("Cookie".into(), "a=1".into())], false)
        .await
        .unwrap();
    let Resolution::Media(m) = r else {
        panic!("{r:?}")
    };
    println!("resolved: {} with {} formats", m.title, m.formats.len());

    let spec = MediaSpec {
        preset: Preset::Best,
        title: Some(m.title.clone()),
        ..Default::default()
    };
    let (v, info, size) = run(
        media_request(
            &url,
            spec,
            None,
            vec![("Cookie".into(), "a=1".into())],
            None,
        ),
        None,
    )
    .await;
    assert_av(&info);
    assert!(
        v.file_name.starts_with("Test clip page") && v.file_name.ends_with(".mp4"),
        "{}",
        v.file_name
    );
    assert_eq!(v.size, Some(size));
    assert_eq!(v.downloaded, size);

    let spec = MediaSpec {
        preset: Preset::AudioMp3,
        title: Some("Just the sound".into()),
        ..Default::default()
    };
    let (v, info, _) = run(media_request(&url, spec, None, vec![], None), None).await;
    assert_eq!(v.file_name, "Just the sound.mp3");
    assert!(info.contains("Audio: mp3") && !info.contains("Video: h264"));
}

#[tokio::test]
#[ignore = "needs the helper tools and a media server"]
async fn live_recording_through_yt_dlp_can_be_stopped() {
    let url = format!("{}/live/index.m3u8", env("BUDDY_MEDIA_URL"));
    let data = PathBuf::from(env("BUDDY_TOOLS_DATA"));
    for (preset, name, video) in [
        (Preset::Best, "On air.mp4", true),
        (Preset::AudioMp3, "On air.mp3", false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (h, mut rx) = Engine::start(Config {
            download_dir: dir.path().into(),
            category_folders: false,
            data_dir: Some(data.clone()),
            ..Default::default()
        });
        let spec = MediaSpec {
            preset,
            title: Some("On air".into()),
            live: true,
            ..Default::default()
        };
        let id = h
            .add(media_request(&url, spec, None, vec![], None))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(15)).await;
        // (The tools folder's database may hold rows from other runs.)
        let v = h.list().await.into_iter().find(|v| v.id == id).unwrap();
        println!("recording: live={} {} bytes", v.live, v.downloaded);
        assert!(v.live && v.downloaded > 0, "{v:?}");
        h.stop_recording(id).unwrap();
        let v = tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                match rx.recv().await {
                    Ok(Event::State(v))
                        if v.id == id && matches!(v.state, State::Completed | State::Failed) =>
                    {
                        break v
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("didn't stop");
        assert_eq!(v.state, State::Completed, "{:?}", v.error);
        assert_eq!(v.file_name, name);
        let out = std::process::Command::new(data.join("tools").join("ffmpeg"))
            .args(["-hide_banner", "-i"])
            .arg(dir.path().join(name))
            .args(["-f", "null", "-"])
            .output()
            .unwrap();
        let info = String::from_utf8_lossy(&out.stderr);
        println!("{info}");
        assert!(out.status.success(), "doesn't play");
        assert!(info.contains("Audio:"), "no sound");
        assert_eq!(info.contains("Video: h264"), video);
        // Only the finished file is left: no working folder.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        h.remove(vec![id], false).unwrap();
        h.shutdown().await;
    }
}
