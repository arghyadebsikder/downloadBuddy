//! What a shell like Android drives: holds, network changes, published files, its own yt-dlp.
use buddy_core::media::{resolver, ytdlp::MediaSpec, MediaBackend, MediaExit};
use buddy_core::*;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::broadcast::Receiver;

async fn server() -> String {
    format!(
        "http://{}",
        test_server::serve(([127, 0, 0, 1], 0).into()).await
    )
}

fn cfg(dir: &std::path::Path) -> Config {
    Config {
        download_dir: dir.into(),
        category_folders: false,
        min_segment: 256 * 1024,
        ..Default::default()
    }
}

fn req(url: String) -> AddRequest {
    AddRequest {
        url,
        start: true,
        ..Default::default()
    }
}

async fn until(rx: &mut Receiver<Event>, id: DownloadId, want: State) -> DownloadView {
    tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            if let Ok(Event::State(v)) = rx.recv().await {
                if v.id == id && (v.state == want || v.state == State::Failed) {
                    assert_eq!(v.state, want, "{:?}", v.error);
                    return v;
                }
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {want:?}"))
}

#[tokio::test]
async fn resume_right_after_pause_keeps_going() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    let id = h
        .add(req(format!("{base}/file/4000000?seed=2&throttle=1m")))
        .await
        .unwrap();
    until(&mut rx, id, State::Downloading).await;
    // Both arrive before the old task has stopped.
    h.pause(vec![id]).unwrap();
    h.resume(vec![id]).unwrap();
    until(&mut rx, id, State::Completed).await;
}

#[tokio::test]
async fn a_hold_stops_everything_but_leaves_paused_items_alone() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    let url = |seed: u32| format!("{base}/file/3000000?seed={seed}&throttle=1m");
    let running = h.add(req(url(1))).await.unwrap();
    let paused = h.add(req(url(2))).await.unwrap();
    h.pause(vec![paused]).unwrap();
    until(&mut rx, running, State::Downloading).await;

    h.set_hold(Some("wifi".into())).unwrap();
    let v = until(&mut rx, running, State::Waiting).await;
    assert_eq!(v.wait_reason, Some(WaitReason::Constraint));
    assert_eq!(v.error.unwrap().message, "Waiting for Wi-Fi.");

    // Nothing new starts, not even on "start now".
    let new = h
        .add(AddRequest {
            start_now: true,
            ..req(url(3))
        })
        .await
        .unwrap();
    h.start_now(vec![running]).unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    for v in h.list().await {
        let held = v.id == running || v.id == new;
        assert_eq!(v.state, if held { State::Waiting } else { State::Paused });
    }

    h.set_hold(None).unwrap();
    until(&mut rx, running, State::Completed).await;
    until(&mut rx, new, State::Completed).await;
    let list = h.list().await;
    assert_eq!(
        list.iter().find(|v| v.id == paused).unwrap().state,
        State::Paused
    );
}

#[tokio::test]
async fn a_hold_given_at_the_start_lets_nothing_through() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(Config {
        hold: Some("wifi".into()),
        ..cfg(dir.path())
    });
    let id = h.add(req(format!("{base}/file/1000"))).await.unwrap();
    let v = until(&mut rx, id, State::Waiting).await;
    assert_eq!(v.wait_reason, Some(WaitReason::Constraint));
    h.set_hold(None).unwrap();
    until(&mut rx, id, State::Completed).await;
}

/// A published file leaves its name free: the old entry must not take the newer download along.
#[tokio::test]
async fn removing_an_old_entry_spares_a_newer_download_of_the_same_name() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    for published in [true, false] {
        let url = format!("{base}/file/3000000?seed=4&throttle=1m");
        let old = h.add(req(url.clone())).await.unwrap();
        let name = until(&mut rx, old, State::Completed).await.file_name;
        let file = dir.path().join(&name);
        std::fs::remove_file(&file).unwrap(); // published, or moved by the user
        if published {
            h.set_location(old, Some("content://downloads/7".into()))
                .unwrap();
        }

        // Still running: the old entry has no claim on its part file.
        let new = h.add(req(url.clone())).await.unwrap();
        until(&mut rx, new, State::Downloading).await;
        h.pause(vec![new]).unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let part = dir.path().join(format!("{name}.buddypart"));
        assert!(part.exists());
        h.remove(vec![old], true).unwrap();
        h.list().await;
        assert!(part.exists(), "published: {published}");

        // Finished: nor on the file.
        h.resume(vec![new]).unwrap();
        assert_eq!(until(&mut rx, new, State::Completed).await.file_name, name);
        let older = h.add(req(url)).await.unwrap();
        until(&mut rx, older, State::Completed).await;
        h.remove(vec![new, older], true).unwrap();
        h.list().await;
        assert!(!file.exists(), "deleting both still deletes the file");
    }
}

/// Only a later download (or one already writing) takes a name over, not any that shares it.
#[tokio::test]
async fn a_shared_name_protects_only_the_files_of_the_other_download() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    let url = format!("{base}/file/3000000?seed=4&throttle=1m");
    let file = dir.path().join("a.bin");
    let part = dir.path().join("a.bin.buddypart");
    let named = |start| AddRequest {
        file_name: Some("a.bin".into()),
        start,
        ..req(url.clone())
    };

    // An older entry whose file is gone has no claim on the newer download's.
    let old = h.add(named(true)).await.unwrap();
    until(&mut rx, old, State::Completed).await;
    std::fs::remove_file(&file).unwrap();
    let new = h.add(named(true)).await.unwrap();
    until(&mut rx, new, State::Completed).await;
    h.remove(vec![new], true).unwrap();
    h.list().await;
    assert!(!file.exists(), "delete with file kept the file");
    h.remove(vec![old], false).unwrap();

    // Removing one that never wrote anything leaves the other's part file, either way round.
    for remove_older in [true, false] {
        let older = h.add(named(false)).await.unwrap();
        let newer = h.add(named(false)).await.unwrap();
        let (writer, idle) = if remove_older {
            (newer, older)
        } else {
            (older, newer)
        };
        h.resume(vec![writer]).unwrap();
        until(&mut rx, writer, State::Downloading).await;
        h.pause(vec![writer]).unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        h.remove(vec![idle], true).unwrap();
        h.list().await;
        assert!(part.exists(), "remove_older: {remove_older}");
        h.remove(vec![writer], true).unwrap();
        h.list().await;
        assert!(!part.exists(), "the last one cleans up");
    }
}

#[tokio::test]
async fn the_network_coming_back_requeues_at_once() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    let id = h
        .add(req(format!("http://127.0.0.1:{port}/file/300000?seed=6")))
        .await
        .unwrap();
    let v = until(&mut rx, id, State::Waiting).await;
    assert_eq!(v.wait_reason, Some(WaitReason::Network));
    test_server::serve(([127, 0, 0, 1], port).into()).await;
    h.network_changed(true).unwrap();
    // The engine's own check comes after 5 s at the earliest.
    tokio::time::timeout(Duration::from_secs(4), until(&mut rx, id, State::Completed))
        .await
        .expect("not requeued at once");
}

#[tokio::test]
async fn the_published_location_is_saved() {
    let base = server().await;
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let cfg = Config {
        data_dir: Some(data.path().into()),
        ..cfg(dir.path())
    };
    let (h, mut rx) = Engine::start(cfg.clone());
    let id = h.add(req(format!("{base}/file/1000"))).await.unwrap();
    until(&mut rx, id, State::Completed).await;
    h.set_location(id, Some("content://downloads/7".into()))
        .unwrap();
    assert_eq!(
        h.list().await[0].location.as_deref(),
        Some("content://downloads/7")
    );
    h.shutdown().await;
    let (h, _rx) = Engine::start(cfg);
    assert_eq!(
        h.list().await[0].location.as_deref(),
        Some("content://downloads/7")
    );
}

/// Stands in for the yt-dlp a shell runs itself.
#[derive(Default)]
struct FakeYtdlp {
    args: Mutex<Vec<Vec<String>>>,
    cancelled: Mutex<Vec<String>>,
}

impl MediaBackend for FakeYtdlp {
    fn info(&self, _: &str, args: Vec<String>) -> Result<String, String> {
        self.args.lock().unwrap().push(args);
        Ok(
            r#"{"id":"x","title":"A clip","formats":[{"format_id":"1","ext":"mp4","height":360}]}"#
                .into(),
        )
    }
    fn download(
        &self,
        process_id: &str,
        args: Vec<String>,
        on_line: Box<dyn Fn(&str) + Send + Sync>,
    ) -> MediaExit {
        let at = |flag: &str| args[args.iter().position(|a| a == flag).unwrap() + 1].clone();
        let path = std::path::Path::new(&at("-P")).join(at("-o").replace("%(ext)s", "mp4"));
        let slow = args.last().unwrap().ends_with("slow");
        let live = args.iter().any(|a| a == "--hls-use-mpegts");
        if live {
            std::fs::write(format!("{}.part", path.display()), b"recorded").unwrap();
        }
        self.args.lock().unwrap().push(args);
        on_line("BUDDY 5 10 NA");
        while (slow || live)
            && !self
                .cancelled
                .lock()
                .unwrap()
                .iter()
                .any(|c| c == process_id)
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        if slow || live {
            return MediaExit {
                exit_code: 1,
                stderr_tail: String::new(),
            };
        }
        std::fs::write(&path, b"0123456789").unwrap();
        on_line(&format!("BUDDYFILE {}", path.display()));
        MediaExit {
            exit_code: 0,
            stderr_tail: String::new(),
        }
    }
    fn cancel(&self, process_id: &str) {
        self.cancelled.lock().unwrap().push(process_id.into());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_media_backend_replaces_the_ytdlp_program() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(FakeYtdlp::default());
    let (h, mut rx) = Engine::start_with(cfg(dir.path()), Some(fake.clone()));

    let r = h
        .resolve("https://video.invalid/list", &[], true)
        .await
        .unwrap();
    let resolver::Resolution::Media(m) = r else {
        panic!("{r:?}")
    };
    assert_eq!(m.title, "A clip");

    let add = |url: &str| resolver::media_request(url, MediaSpec::default(), None, vec![], None);
    let id = h.add(add("https://video.invalid/v")).await.unwrap();
    let v = until(&mut rx, id, State::Completed).await;
    assert_eq!((v.file_name.as_str(), v.size), ("video.mp4", Some(10)));

    let slow = h.add(add("https://video.invalid/slow")).await.unwrap();
    until(&mut rx, slow, State::Downloading).await;
    h.pause(vec![slow]).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(fake.cancelled.lock().unwrap().contains(&slow.to_string()));

    for args in fake.args.lock().unwrap().iter() {
        assert!(!args
            .iter()
            .any(|a| a == "--js-runtimes" || a == "--ffmpeg-location"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_a_live_recording_from_a_media_backend_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(FakeYtdlp::default());
    let (h, mut rx) = Engine::start_with(cfg(dir.path()), Some(fake.clone()));
    let spec = MediaSpec {
        live: true,
        ..Default::default()
    };
    // "Stop recording" and pause both end the run and keep the file.
    for (n, stop) in [true, false].into_iter().enumerate() {
        let url = format!("https://video.invalid/{n}");
        let req = resolver::media_request(&url, spec.clone(), None, vec![], None);
        let id = h.add(req).await.unwrap();
        // The listeners must hear it is live: that is what brings up the Stop button.
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(Event::State(v)) = rx.recv().await {
                    if v.id == id && v.state == State::Downloading && v.live {
                        break;
                    }
                }
            }
        })
        .await
        .expect("never shown as live");
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert_eq!(h.list().await.last().unwrap().downloaded, 8);
        if stop {
            h.stop_recording(id).unwrap();
        } else {
            h.pause(vec![id]).unwrap();
        }
        let v = until(&mut rx, id, State::Completed).await;
        // No FFmpeg here, so what was recorded is kept unconverted.
        assert!(v.file_name.ends_with(".ts"), "{}", v.file_name);
        assert_eq!(v.size, Some(8));
        assert_eq!(
            std::fs::read(dir.path().join(&v.file_name)).unwrap(),
            b"recorded"
        );
        assert!(fake.cancelled.lock().unwrap().contains(&id.to_string()));
    }
    // Nothing but the two recordings is left behind.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
}

/// A yt-dlp that finds out what a video is only once it runs: a link ending "live" says so (and
/// leaves a half-written file behind until it is stopped), any other is downloaded.
#[derive(Default)]
struct SaysIfLive {
    args: Mutex<Vec<Vec<String>>>,
    lookups: Mutex<u32>,
    stop: std::sync::atomic::AtomicBool,
    /// The title it reports to a download that asked for one.
    title: &'static str,
}

impl MediaBackend for SaysIfLive {
    fn info(&self, _: &str, args: Vec<String>) -> Result<String, String> {
        *self.lookups.lock().unwrap() += 1;
        let url = args.last().unwrap();
        if url.ends_with("secret") {
            return Err("ERROR: Sign in to confirm your age".into());
        }
        Ok(
            serde_json::json!({ "id": "x", "title": "A clip", "is_live": url.ends_with("live"),
            "formats": [{ "format_id": "1", "ext": "mp4", "height": 360 }] })
            .to_string(),
        )
    }
    fn download(
        &self,
        _: &str,
        args: Vec<String>,
        on_line: Box<dyn Fn(&str) + Send + Sync>,
    ) -> MediaExit {
        use std::sync::atomic::Ordering::SeqCst;
        self.stop.store(false, SeqCst);
        self.args.lock().unwrap().push(args.clone());
        let at = |flag: &str| {
            args.iter()
                .position(|a| a == flag)
                .map(|i| args[i + 1].clone())
        };
        let dir = std::path::PathBuf::from(at("-P").unwrap());
        let out = at("-o").unwrap();
        if let Some(file) = at("before_dl:%(title)j") {
            let json = serde_json::to_string(self.title).unwrap();
            std::fs::write(file, format!("{json}\n")).unwrap();
        }
        let wait = || {
            for _ in 0..500 {
                if self.stop.load(SeqCst) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            MediaExit {
                exit_code: 1,
                stderr_tail: String::new(),
            }
        };
        if args.iter().any(|a| a == "--hls-use-mpegts") {
            std::fs::write(dir.join(out.replace("%(ext)s", "mp4.part")), b"recorded").unwrap();
            return wait();
        }
        if args.last().unwrap().ends_with("live") {
            std::fs::write(dir.join(out.replace("%(ext)s", "f1.mp4.part")), b"half").unwrap();
            on_line("BUDDYLIVE True");
            return wait();
        }
        on_line("BUDDYLIVE False");
        let path = dir.join(out.replace("%(ext)s", "mp4"));
        std::fs::write(&path, b"0123456789").unwrap();
        if args.iter().any(|a| a == "--write-subs") {
            std::fs::write(dir.join(out.replace("%(ext)s", "en.vtt")), b"words").unwrap();
        }
        on_line(&format!("BUDDYFILE {}", path.display()));
        MediaExit {
            exit_code: 0,
            stderr_tail: String::new(),
        }
    }
    fn cancel(&self, _: &str) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

fn names(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[tokio::test(flavor = "multi_thread")]
async fn a_video_added_before_the_lookup_that_turns_out_live_is_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(SaysIfLive::default());
    let (h, mut rx) = Engine::start_with(cfg(dir.path()), Some(fake.clone()));
    let spec = MediaSpec {
        title: Some("Show".into()),
        ..Default::default() // not known to be live
    };
    let req = resolver::media_request("https://video.invalid/live", spec, None, vec![], None);
    let id = h.add(req).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Ok(Event::State(v)) = rx.recv().await {
                if v.id == id && v.state == State::Downloading && v.live {
                    break;
                }
            }
        }
    })
    .await
    .expect("never shown as live");
    tokio::time::sleep(Duration::from_millis(700)).await;
    {
        let runs = fake.args.lock().unwrap();
        assert_eq!(runs.len(), 2);
        let has = |run: usize, a: &str| runs[run].iter().any(|x| x == a);
        assert!(has(0, "before_dl:BUDDYLIVE %(is_live)s") && !has(0, "--hls-use-mpegts"));
        assert!(has(1, "--hls-use-mpegts") && !has(1, "before_dl:BUDDYLIVE %(is_live)s"));
    }
    h.stop_recording(id).unwrap();
    let v = until(&mut rx, id, State::Completed).await;
    assert_eq!(v.file_name, "Show.ts"); // the name chosen (no FFmpeg here to make an MP4)
    assert_eq!(v.size, Some(8));
    // The half-written file of the first run is gone.
    assert_eq!(names(dir.path()), ["Show.ts"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_added_without_a_title_gets_it_when_it_is_known() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(SaysIfLive {
        title: "Real\ntitle", // some sites' titles are whole captions
        ..Default::default()
    });
    let (h, mut rx) = Engine::start_with(cfg(dir.path()), Some(fake.clone()));
    let add = |spec: MediaSpec| {
        resolver::media_request("https://video.invalid/v", spec, None, vec![], None)
    };
    std::fs::write(dir.path().join("Real title.mp4"), b"another").unwrap();
    let spec = MediaSpec {
        subs: true,
        ..Default::default()
    };
    let id = h.add(add(spec)).await.unwrap();
    let v = until(&mut rx, id, State::Completed).await;
    assert_eq!(v.file_name, "Real title 1.mp4"); // nothing is written over
    assert_eq!(
        names(dir.path()),
        ["Real title 1.en.vtt", "Real title 1.mp4", "Real title.mp4"]
    );
    // One that has its title keeps it, and isn't asked for another.
    let spec = MediaSpec {
        title: Some("Mine".into()),
        ..Default::default()
    };
    let id = h.add(add(spec)).await.unwrap();
    assert_eq!(
        until(&mut rx, id, State::Completed).await.file_name,
        "Mine.mp4"
    );
    let last = fake.args.lock().unwrap().pop().unwrap();
    assert!(!last.iter().any(|a| a == "before_dl:%(title)j"));
}

#[tokio::test]
async fn videos_added_without_a_title_never_share_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(SaysIfLive::default());
    let (h, _rx) = Engine::start_with(cfg(dir.path()), Some(fake));
    let mut got = vec![];
    for (link, preset) in [
        ("a", "best"),
        ("b", "best"),
        ("c", "audioM4a"),
        ("d", "best"),
    ] {
        let spec = MediaSpec {
            preset: serde_json::from_value(preset.into()).unwrap(),
            ..Default::default()
        };
        let url = format!("https://video.invalid/{link}");
        let mut req = resolver::media_request(&url, spec, None, vec![], None);
        req.start = false;
        let id = h.add(req).await.unwrap();
        let list = h.list().await;
        got.push(list.iter().find(|v| v.id == id).unwrap().file_name.clone());
    }
    // yt-dlp names its working files after the part before the extension.
    assert_eq!(
        got,
        ["video.mp4", "video 1.mp4", "video 2.m4a", "video 3.mp4"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn another_downloads_leftover_recording_is_not_taken() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("Show.mp4.buddyparts");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("rec.mp4.part"), b"someone else's").unwrap();
    let fake = Arc::new(SaysIfLive::default());
    let (h, mut rx) = Engine::start_with(cfg(dir.path()), Some(fake));
    let spec = MediaSpec {
        title: Some("Show".into()),
        ..Default::default()
    };
    let req = resolver::media_request("https://video.invalid/v", spec, None, vec![], None);
    let id = h.add(req).await.unwrap();
    let v = until(&mut rx, id, State::Completed).await;
    assert_eq!(
        std::fs::read(dir.path().join(&v.file_name)).unwrap(),
        b"0123456789"
    );
    assert!(work.join("rec.mp4.part").is_file());
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_an_untitled_recording_with_its_file_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(SaysIfLive {
        title: "Real title",
        ..Default::default()
    });
    let (h, _rx) = Engine::start_with(cfg(dir.path()), Some(fake));
    let req = resolver::media_request(
        "https://video.invalid/live",
        MediaSpec::default(),
        None,
        vec![],
        None,
    );
    let id = h.add(req).await.unwrap();
    let rec = dir.path().join("video.mp4.buddyparts").join("rec.mp4.part");
    tokio::time::timeout(Duration::from_secs(20), async {
        while !rec.is_file() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("never recorded");
    h.remove(vec![id], true).unwrap();
    // The recording is still closed and saved by its task; then it has to go too.
    tokio::time::timeout(Duration::from_secs(20), async {
        while !names(dir.path()).is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("left behind: {:?}", names(dir.path())));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn lookups_are_remembered_but_not_live_ones_or_failures() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(SaysIfLive::default());
    let (h, _rx) = Engine::start_with(cfg(dir.path()), Some(fake.clone()));
    // A video site's page: nothing is asked of the site itself before yt-dlp.
    let video = "https://www.youtube.com/watch?v=one";
    let lookups = || *fake.lookups.lock().unwrap();
    for _ in 0..2 {
        let r = h.resolve(video, &[], false).await.unwrap();
        assert!(matches!(r, resolver::Resolution::Media(_)), "{r:?}");
    }
    assert_eq!(lookups(), 1);
    // Signed in, it may show something else.
    let cookie = [("Cookie".to_string(), "a=1".to_string())];
    h.resolve(video, &cookie, false).await.unwrap();
    h.resolve(video, &cookie, false).await.unwrap();
    assert_eq!(lookups(), 2);
    for (url, runs) in [
        ("https://www.youtube.com/watch?v=live", 2),
        // Refused the quick way, a YouTube video is asked about the normal way too.
        ("https://www.youtube.com/watch?v=secret", 4),
    ] {
        let before = lookups();
        h.resolve(url, &[], false).await.unwrap();
        h.resolve(url, &[], false).await.unwrap();
        assert_eq!(lookups(), before + runs, "{url}");
    }
    h.warm_media(); // the shell's yt-dlp is left to the shell
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recording_left_by_a_crash_is_saved_not_recorded_over() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("video.mp4.buddyparts");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("rec.mp4.part"), b"from before").unwrap();
    let fake = Arc::new(FakeYtdlp::default());
    let (h, mut rx) = Engine::start_with(cfg(dir.path()), Some(fake.clone()));
    let spec = MediaSpec {
        live: true,
        ..Default::default()
    };
    let req = resolver::media_request("https://video.invalid/v", spec, None, vec![], None);
    let id = h.add(req).await.unwrap();
    let v = until(&mut rx, id, State::Completed).await;
    assert_eq!(
        std::fs::read(dir.path().join(&v.file_name)).unwrap(),
        b"from before"
    );
    assert!(fake.args.lock().unwrap().is_empty(), "yt-dlp was run");
}
