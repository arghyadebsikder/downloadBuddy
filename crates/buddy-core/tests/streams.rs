//! HLS and DASH downloads against the test server's generated streams, through the whole engine.
use buddy_core::media::resolver::{stream_request, Resolution};
use buddy_core::media::tools;
use buddy_core::stream::StreamSpec;
use buddy_core::*;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use test_server::streams::{init_plain, seg_plain, LIVE_SEED, SEG, SEGMENTS};
use tokio::sync::broadcast::{error::RecvError, Receiver};

async fn server() -> String {
    format!(
        "http://{}",
        test_server::serve(([127, 0, 0, 1], 0).into()).await
    )
}

fn cfg(dir: &Path) -> Config {
    Config {
        download_dir: dir.into(),
        category_folders: false,
        ..Default::default()
    }
}

/// Waits until the download ends one way or the other.
async fn finish(rx: &mut Receiver<Event>, id: DownloadId, secs: u64) -> DownloadView {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        match tokio::time::timeout(end.saturating_duration_since(Instant::now()), rx.recv()).await {
            Err(_) => panic!("timed out"),
            Ok(Err(RecvError::Lagged(_))) => continue,
            Ok(Err(e)) => panic!("{e}"),
            Ok(Ok(Event::State(v)))
                if v.id == id && matches!(v.state, State::Completed | State::Failed) =>
            {
                return v
            }
            _ => {}
        }
    }
}

fn concat(parts: Vec<Vec<u8>>) -> Vec<u8> {
    parts.into_iter().flatten().collect()
}

fn segs(seed: u64, n: usize) -> Vec<Vec<u8>> {
    (0..n).map(|i| seg_plain(seed, i)).collect()
}

async fn grab(
    path: String,
    name: &str,
    spec: StreamSpec,
) -> (DownloadView, Vec<u8>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    let mut req = stream_request(&path, spec, None, vec![], None);
    req.file_name = Some(name.into());
    let id = h.add(req).await.unwrap();
    let v = finish(&mut rx, id, 30).await;
    let data = if v.state == State::Completed {
        std::fs::read(dir.path().join(&v.file_name)).unwrap()
    } else {
        vec![]
    };
    (v, data, dir)
}

fn spec720() -> StreamSpec {
    StreamSpec {
        height: Some(720),
        ..Default::default()
    }
}

fn no_ffmpeg() -> bool {
    tools::find(None, tools::Tool::Ffmpeg).is_none()
}

#[tokio::test]
async fn hls_vod_downloads_in_order() {
    let s = server().await;
    let (v, data, dir) = grab(format!("{s}/hls/vod/master.m3u8"), "out.ts", spec720()).await;
    assert_eq!(v.state, State::Completed, "{:?}", v.error);
    assert_eq!(data, concat(segs(720, SEGMENTS)));
    assert_eq!(
        v.file_name, "out.ts",
        "saved under the name that was asked for"
    );
    assert!(
        !dir.path().join("out.ts.buddyparts").exists(),
        "work folder is cleaned up"
    );
}

#[tokio::test]
async fn quality_choice_follows_the_height() {
    let s = server().await;
    let (_, data, _d) = grab(
        format!("{s}/hls/vod/master.m3u8"),
        "out.ts",
        StreamSpec {
            height: Some(480),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(data, concat(segs(360, SEGMENTS)));
    let (_, best, _d) = grab(
        format!("{s}/hls/vod/master.m3u8"),
        "out.ts",
        StreamSpec::default(),
    )
    .await;
    assert_eq!(best, concat(segs(720, SEGMENTS)));
}

#[tokio::test]
async fn hls_aes_128_is_decrypted() {
    let s = server().await;
    for kind in ["aes", "aesiv"] {
        let (v, data, _d) = grab(format!("{s}/hls/{kind}/master.m3u8"), "out.ts", spec720()).await;
        assert_eq!(v.state, State::Completed, "{kind}: {:?}", v.error);
        assert_eq!(data, concat(segs(720, SEGMENTS)), "{kind}");
    }
}

#[tokio::test]
async fn hls_fmp4_gets_its_init_segment() {
    let s = server().await;
    let (v, data, _d) = grab(format!("{s}/hls/fmp4/master.m3u8"), "out.mp4", spec720()).await;
    assert_eq!(v.state, State::Completed, "{:?}", v.error);
    let mut want = init_plain(720);
    want.extend(concat(segs(720, SEGMENTS)));
    assert_eq!(data, want);
}

#[tokio::test]
async fn hls_byte_ranges() {
    let s = server().await;
    let (v, data, _d) = grab(
        format!("{s}/hls/byterange/master.m3u8"),
        "out.ts",
        spec720(),
    )
    .await;
    assert_eq!(v.state, State::Completed, "{:?}", v.error);
    let mut all = vec![0u8; SEG * SEGMENTS];
    test_server::fill(720, 0, 0, &mut all);
    assert_eq!(data, all);
}

#[tokio::test]
async fn flaky_segments_are_retried() {
    let s = server().await;
    let (v, data, _d) = grab(format!("{s}/hls/flaky/master.m3u8"), "out.ts", spec720()).await;
    assert_eq!(v.state, State::Completed, "{:?}", v.error);
    assert_eq!(data, concat(segs(720, SEGMENTS)));
}

#[tokio::test]
async fn without_ffmpeg_a_ts_stream_keeps_its_format() {
    if !no_ffmpeg() {
        return;
    }
    let s = server().await;
    let (v, data, _d) = grab(format!("{s}/hls/vod/master.m3u8"), "movie.mp4", spec720()).await;
    assert_eq!(v.state, State::Completed, "{:?}", v.error);
    assert_eq!(v.file_name, "movie.ts");
    assert_eq!(data, concat(segs(720, SEGMENTS)));
}

#[tokio::test]
async fn drm_streams_are_refused() {
    let s = server().await;
    let (v, _, _d) = grab(format!("{s}/hls/drm/master.m3u8"), "out.ts", spec720()).await;
    assert_eq!(v.state, State::Failed);
    assert_eq!(v.error.unwrap().code, "E_DRM");
    let (v, _, _d) = grab(format!("{s}/dash/drm/manifest.mpd"), "out.mp4", spec720()).await;
    assert_eq!(v.state, State::Failed);
    assert_eq!(v.error.unwrap().code, "E_DRM");
}

#[tokio::test]
async fn resolver_reports_streams_and_protection() {
    let s = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = Engine::start(cfg(dir.path()));
    match h
        .resolve(&format!("{s}/hls/vod/master.m3u8"), &[], false)
        .await
        .unwrap()
    {
        Resolution::Stream(i) => {
            assert_eq!(i.heights, vec![720, 360]);
            assert!(!i.live);
        }
        r => panic!("{r:?}"),
    }
    assert!(matches!(
        h.resolve(&format!("{s}/hls/drm/master.m3u8"), &[], false)
            .await
            .unwrap(),
        Resolution::Protected
    ));
    assert!(
        matches!(h.resolve(&format!("{s}/hls/live/index.m3u8"), &[], false).await.unwrap(), Resolution::Stream(i) if i.live)
    );
    match h
        .resolve(&format!("{s}/dash/template/manifest.mpd"), &[], false)
        .await
        .unwrap()
    {
        Resolution::Stream(i) => assert_eq!(i.heights, vec![720, 360]),
        r => panic!("{r:?}"),
    }
    assert!(matches!(
        h.resolve(&format!("{s}/file/1000"), &[], false)
            .await
            .unwrap(),
        Resolution::Direct
    ));
}

#[tokio::test]
async fn dash_audio_track_downloads() {
    let s = server().await;
    for kind in ["template", "timeline", "list"] {
        let (v, data, _d) = grab(
            format!("{s}/dash/{kind}/manifest.mpd"),
            "a.m4a",
            StreamSpec {
                audio_only: true,
                ..Default::default()
            },
        )
        .await;
        assert_eq!(v.state, State::Completed, "{kind}: {:?}", v.error);
        let mut want = init_plain(5);
        want.extend(concat(segs(5, SEGMENTS)));
        assert_eq!(data, want, "{kind}");
    }
}

#[tokio::test]
async fn dash_video_needs_ffmpeg_to_join_audio() {
    if !no_ffmpeg() {
        return;
    }
    let s = server().await;
    let (v, _, _d) = grab(
        format!("{s}/dash/template/manifest.mpd"),
        "v.mp4",
        spec720(),
    )
    .await;
    assert_eq!(v.state, State::Failed);
    assert_eq!(v.error.unwrap().code, "E_TOOLS_MISSING");
}

#[tokio::test]
async fn pause_then_resume_keeps_finished_segments() {
    let s = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(Config {
        max_connections: 2,
        ..cfg(dir.path())
    });
    let mut req = stream_request(
        &format!("{s}/hls/slow/master.m3u8"),
        spec720(),
        None,
        vec![],
        None,
    );
    req.file_name = Some("slow.ts".into());
    req.connections = Some(2);
    let id = h.add(req).await.unwrap();
    // wait until a few segments are on disk, then pause
    let work: PathBuf = dir.path().join("slow.ts.buddyparts");
    let t = Instant::now();
    loop {
        let n = std::fs::read_dir(&work)
            .map(|d| {
                d.flatten()
                    .filter(|f| !f.file_name().to_string_lossy().ends_with(".tmp"))
                    .count()
            })
            .unwrap_or(0);
        if n >= 3 {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(10));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    h.pause(vec![id]).unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    let kept = std::fs::read_dir(&work).unwrap().flatten().count();
    assert!(kept >= 3, "finished segments stay after a pause");
    assert_eq!(h.list().await[0].state, State::Paused);
    h.resume(vec![id]).unwrap();
    let v = finish(&mut rx, id, 30).await;
    assert_eq!(v.state, State::Completed, "{:?}", v.error);
    assert_eq!(
        std::fs::read(dir.path().join(&v.file_name)).expect(&format!(
            "{:?} in {:?}",
            v.file_name,
            std::fs::read_dir(dir.path())
                .unwrap()
                .flatten()
                .map(|f| f.file_name())
                .collect::<Vec<_>>()
        )),
        concat(segs(720, SEGMENTS))
    );
}

fn live_pieces(data: &[u8]) -> Vec<usize> {
    assert_eq!(data.len() % SEG, 0);
    (0..data.len() / SEG)
        .map(|k| {
            (0..64)
                .find(|i| seg_plain(LIVE_SEED, *i) == data[k * SEG..(k + 1) * SEG])
                .expect("a known segment")
        })
        .collect()
}

#[tokio::test]
async fn live_recording_ends_with_the_stream() {
    let s = server().await;
    let (v, data, _d) = grab(
        format!("{s}/hls/live/index.m3u8?end=7"),
        "live.ts",
        StreamSpec::default(),
    )
    .await;
    assert_eq!(v.state, State::Completed, "{:?}", v.error);
    let pieces = live_pieces(&data);
    assert!(pieces.len() >= 5, "{pieces:?}");
    assert!(
        pieces.windows(2).all(|w| w[1] == w[0] + 1),
        "in order, no repeats: {pieces:?}"
    );
    assert_eq!(*pieces.last().unwrap(), 6);
}

#[tokio::test]
async fn stop_recording_keeps_the_file() {
    let s = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    let mut req = stream_request(
        &format!("{s}/hls/live/index.m3u8"),
        StreamSpec::default(),
        None,
        vec![],
        None,
    );
    req.file_name = Some("rec.ts".into());
    let id = h.add(req).await.unwrap();
    // It only turns out to be live once the playlist is read: the listeners must still hear it.
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(Event::State(v)) = rx.recv().await {
                if v.live {
                    break;
                }
            }
        }
    })
    .await
    .expect("never announced as live");
    tokio::time::sleep(Duration::from_millis(3200)).await;
    let v = h.list().await.remove(0);
    assert!(v.live, "shows as live");
    assert!(v.downloaded > 0);
    h.stop_recording(id).unwrap();
    let v = finish(&mut rx, id, 15).await;
    assert_eq!(v.state, State::Completed, "{:?}", v.error);
    let data = std::fs::read(dir.path().join(&v.file_name)).unwrap();
    assert!(live_pieces(&data).len() >= 3);
}

#[tokio::test]
async fn removing_a_stream_download_cleans_up() {
    let s = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = Engine::start(cfg(dir.path()));
    let mut req = stream_request(
        &format!("{s}/hls/slow/master.m3u8"),
        spec720(),
        None,
        vec![],
        None,
    );
    req.file_name = Some("gone.ts".into());
    let id = h.add(req).await.unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    h.remove(vec![id], true).unwrap();
    // Cleanup retries while a segment write still holds the folder, so wait for it.
    let left = || {
        std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|f| f.file_name())
            .collect::<Vec<_>>()
    };
    for _ in 0..50 {
        if left().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("left behind: {:?}", left());
}

// ---------- tools manager (against the test server, never the internet) ----------

fn source(s: &str, size: u64, bad: bool) -> tools::Source {
    tools::Source {
        url: format!("{s}/file/{size}?seed=1"),
        sums_url: format!("{s}/sums/{size}{}", if bad { "?bad" } else { "" }),
        file: "tool.bin".into(),
        zip_entries: vec![],
    }
}

#[tokio::test]
async fn tool_install_verifies_the_checksum() {
    let s = server().await;
    let dir = tempfile::tempdir().unwrap();
    let seen = std::sync::atomic::AtomicU64::new(0);
    let p = tools::install_from(
        &source(&s, 300_000, false),
        tools::Tool::YtDlp,
        dir.path(),
        &|d, _| seen.store(d, std::sync::atomic::Ordering::Relaxed),
    )
    .await
    .unwrap();
    assert!(p.is_file());
    assert_eq!(std::fs::metadata(&p).unwrap().len(), 300_000);
    assert_eq!(seen.load(std::sync::atomic::Ordering::Relaxed), 300_000);
    assert!(!tools::update_due(dir.path(), tools::Tool::YtDlp));
}

#[tokio::test]
async fn tool_with_a_wrong_checksum_is_not_installed() {
    let s = server().await;
    let dir = tempfile::tempdir().unwrap();
    let e = tools::install_from(
        &source(&s, 300_000, true),
        tools::Tool::YtDlp,
        dir.path(),
        &|_, _| {},
    )
    .await
    .unwrap_err();
    assert_eq!(e.code(), "E_TOOL_CHECKSUM");
    assert!(
        tools::find(Some(dir.path()), tools::Tool::YtDlp).is_none()
            || !dir
                .path()
                .join("tools")
                .join(if cfg!(windows) {
                    "yt-dlp.exe"
                } else {
                    "yt-dlp"
                })
                .exists()
    );
    assert!(
        !dir.path().join("tools/yt-dlp.download").exists(),
        "the bad file is deleted"
    );
}
