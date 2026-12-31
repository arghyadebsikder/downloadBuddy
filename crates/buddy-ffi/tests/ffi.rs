//! The engine the way Kotlin drives it, with fake callbacks, against the test server.
use buddy_ffi::*;
use serde_json::{json, Value};
use std::{
    sync::{
        mpsc::{channel, Receiver, Sender},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

struct Events(Sender<Value>);
impl EventListener for Events {
    fn on_event(&self, event_json: String) {
        let _ = self.0.send(serde_json::from_str(&event_json).unwrap());
    }
}

/// yt-dlp: one video, "downloaded" by writing a small file.
struct FakeMedia;
impl MediaGateway for FakeMedia {
    fn info(&self, _: String, args: Vec<String>) -> Result<String, FfiError> {
        if args.last().unwrap().contains("secret") {
            return Err(FfiError::Failed {
                code: "E_OTHER".into(),
                detail: "ERROR: Sign in to confirm your age".into(),
            });
        }
        Ok(json!({ "id": "x1", "title": "Clip", "formats": [
            { "format_id": "18", "ext": "mp4", "height": 360, "vcodec": "h264", "acodec": "aac" }
        ] })
        .to_string())
    }
    fn download(&self, _: String, args: Vec<String>, sink: Arc<LineSink>) -> MediaExit {
        let after = |flag: &str| args[args.iter().position(|a| a == flag).unwrap() + 1].clone();
        let file = std::path::Path::new(&after("-P")).join(after("-o").replace("%(ext)s", "mp4"));
        std::fs::write(&file, b"video").unwrap();
        sink.line("BUDDY 5 5 NA".into());
        sink.line(format!("BUDDYFILE {}", file.display()));
        MediaExit {
            exit_code: 0,
            stderr_tail: String::new(),
        }
    }
    fn cancel(&self, _: String) {}
}

struct Rig {
    dir: tempfile::TempDir,
    engine: Arc<BuddyEngine>,
    events: Receiver<Value>,
    /// Runs the test server and the test's own requests.
    rt: tokio::runtime::Runtime,
    base: String,
}

fn open(dir: &std::path::Path) -> (Arc<BuddyEngine>, Receiver<Value>) {
    let (tx, rx) = channel();
    let s = |p: &str| dir.join(p).to_string_lossy().into_owned();
    let init = EngineInit {
        data_dir: s("data"),
        download_dir: s("downloads"),
        cache_dir: s("cache"),
        ffmpeg_path: None,
        ffmpeg_lib_path: None,
        hold: None,
    };
    let engine = BuddyEngine::new(init, Box::new(Events(tx)), Some(Box::new(FakeMedia))).unwrap();
    (engine, rx)
}

impl Rig {
    fn new() -> Rig {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let base = rt.block_on(test_server::serve(([127, 0, 0, 1], 0).into()));
        let dir = tempfile::tempdir().unwrap();
        // A settings file with only some fields: the rest keep the first-run values.
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        std::fs::write(
            dir.path().join("data/settings.json"),
            r#"{"torrentDht": false, "minSegment": 262144}"#,
        )
        .unwrap();
        let (engine, events) = open(dir.path());
        Rig {
            dir,
            engine,
            events,
            rt,
            base: format!("http://{base}"),
        }
    }

    /// Waits for a state event of `id`.
    fn until(&self, id: &str, state: &str) -> Value {
        let end = Instant::now() + Duration::from_secs(40);
        loop {
            let e = self
                .events
                .recv_timeout(end.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|_| panic!("timed out waiting for {state}"));
            let v = &e["data"];
            if e["type"] == "state" && v["id"] == id {
                if v["state"] == state {
                    return v.clone();
                }
                assert_ne!(v["state"], "failed", "{v}");
            }
        }
    }

    fn list(&self) -> Vec<Value> {
        serde_json::from_str(&self.engine.list()).unwrap()
    }

    fn add(&self, path: &str) -> String {
        let url = format!("{}{path}", self.base);
        self.engine
            .add(json!({ "url": url, "start": true }).to_string())
            .unwrap()
    }
}

fn parsed(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

fn code(e: FfiError) -> String {
    let FfiError::Failed { code, .. } = e;
    code
}

#[test]
fn downloads_pause_resume_and_stay_after_a_restart() {
    let r = Rig::new();
    let url = format!("{}/file/3000000?seed=3&throttle=1m", r.base);
    let probe = parsed(&r.engine.probe(url, String::new()).unwrap());
    assert_eq!(probe["size"], 3_000_000);
    assert_eq!(probe["ranges"], true);

    let id = r.add("/file/3000000?seed=3&throttle=1m");
    r.until(&id, "downloading");
    r.engine.pause(vec![id.clone()]).unwrap();
    r.until(&id, "paused");
    let list = r.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["state"], "paused");
    let details = parsed(&r.engine.details(id.clone()).unwrap());
    assert_eq!(details["view"]["id"], id.as_str());

    r.engine.resume(vec![id.clone()]).unwrap();
    let v = r.until(&id, "completed");
    let file =
        std::path::Path::new(v["dir"].as_str().unwrap()).join(v["fileName"].as_str().unwrap());
    assert_eq!(file.metadata().unwrap().len(), 3_000_000);

    r.engine
        .set_location(id.clone(), Some("content://media/1".into()))
        .unwrap();
    assert_eq!(r.list()[0]["location"], "content://media/1");

    r.engine.shutdown();
    let (again, _events) = open(r.dir.path());
    assert_eq!(parsed(&again.list())[0]["location"], "content://media/1");
    again.remove(vec![id], true).unwrap();
    assert_eq!(again.list(), "[]");
    // Published: whatever has the old name now is not this download's to delete.
    assert!(file.exists());
    again.shutdown();
}

#[test]
fn settings_round_trip() {
    let r = Rig::new();
    let first = parsed(&r.engine.settings());
    assert_eq!(first["maxActive"], 2);
    assert_eq!(first["autoResume"], true);
    assert_eq!(first["torrentSeedMinutes"], 60);
    assert_eq!(first["torrentDht"], false);
    let downloads = r.dir.path().join("downloads");
    assert_eq!(first["downloadDir"], downloads.to_str().unwrap());

    let set = r.engine.set_settings(r#"{"maxActive": 4}"#.into()).unwrap();
    assert_eq!(parsed(&set)["maxActive"], 4);
    assert_eq!(parsed(&set)["downloadDir"], first["downloadDir"]);
    let bad = r.engine.set_settings(r#"{"maxActive": 99}"#.into());
    assert_eq!(code(bad.unwrap_err()), "E_SETTINGS");
    r.engine.set_speed_limit(None, Some(5_000_000)).unwrap();

    r.engine.shutdown();
    let (again, _events) = open(r.dir.path());
    let now = parsed(&again.settings());
    assert_eq!(now["maxActive"], 4);
    assert_eq!(now["speedLimit"], 5_000_000);
}

#[test]
fn a_hold_and_bad_input() {
    let r = Rig::new();
    r.engine.set_hold(Some("wifi".into())).unwrap();
    let id = r.add("/file/1000?seed=1");
    assert_eq!(r.until(&id, "waiting")["waitReason"], "constraint");
    r.engine.network_changed(true).unwrap();
    r.engine.set_hold(None).unwrap();
    r.until(&id, "completed");
    r.engine.run_schedule(false, "nothing".into()).unwrap();

    assert_eq!(code(r.engine.add("{".into()).unwrap_err()), "E_BAD_REQUEST");
    assert_eq!(
        code(r.engine.pause(vec!["x".into()]).unwrap_err()),
        "E_BAD_REQUEST"
    );
    let finish = r.engine.run_schedule(true, "dance".into());
    assert_eq!(code(finish.unwrap_err()), "E_BAD_REQUEST");
    assert!(r.engine.details("x".into()).is_none());
}

#[test]
fn yt_dlp_goes_through_the_gateway() {
    let r = Rig::new();
    let page = format!("{}/page", r.base);
    let found = parsed(
        &r.engine
            .resolve(page.clone(), String::new(), false)
            .unwrap(),
    );
    assert_eq!(found["kind"], "media");
    assert_eq!(found["title"], "Clip");
    let secret = r
        .engine
        .resolve(format!("{page}?secret"), String::new(), false)
        .unwrap();
    assert_eq!(parsed(&secret)["kind"], "needsSignIn");

    let spec = json!({ "preset": "best", "title": "Clip" }).to_string();
    let id = r
        .engine
        .add_media(page, spec, String::new(), None, Some("share".into()))
        .unwrap();
    let v = r.until(&id, "completed");
    assert_eq!(v["fileName"], "Clip.mp4");
    assert_eq!(v["size"], 5);
}

#[test]
fn link_class_and_preview() {
    assert_eq!(link_class("https://youtu.be/abc".into()), "video");
    assert_eq!(link_class("https://vimeo.com/someone".into()), "videoSite");
    assert_eq!(link_class("https://example.com/a.zip".into()), "other");
    let r = Rig::new();
    let headers = json!([["User-Agent", "Phone/1"]]).to_string();
    let p = parsed(&r.engine.preview(format!("{}/og", r.base), headers));
    assert_eq!(p["title"], "Clip & Phone/1");
    assert_eq!(p["thumbnail"], "https://img.invalid/t.jpg");
    // Nothing to read, or nothing to reach: all null.
    let empty = json!({ "title": null, "uploader": null, "thumbnail": null });
    for url in [
        format!("{}/page", r.base),
        "http://127.0.0.1:1/".into(),
        "x".into(),
    ] {
        assert_eq!(parsed(&r.engine.preview(url, String::new())), empty);
    }
}

#[test]
fn torrent_info_and_add() {
    let r = Rig::new();
    let mut torrent = b"d4:infod6:lengthi3e4:name5:a.txt12:piece lengthi16384e6:pieces20:".to_vec();
    torrent.extend([7u8; 20]);
    torrent.extend(b"ee");
    let info = r.engine.torrent_info_file(torrent).unwrap();
    assert_eq!(parsed(&info)["files"][0]["path"], "a.txt");
    let id = r.engine.add_torrent(info, Some(vec![0]), None).unwrap();
    assert_eq!(r.list()[0]["kind"], "torrent");
    r.engine.stop_seeding(vec![id.clone()]).unwrap();
    r.engine.remove(vec![id], true).unwrap();
    assert!(r.list().is_empty());
    r.engine.shutdown();
}

/// Calls back into the engine, which Kotlin is allowed to do.
struct Hooks {
    engine: OnceLock<Arc<BuddyEngine>>,
    seen: Mutex<Vec<String>>,
}
struct HookRef(Arc<Hooks>);
impl BridgeHooks for HookRef {
    fn open_app(&self, view: Option<String>) {
        let n = parsed(&self.0.engine.get().unwrap().list())
            .as_array()
            .unwrap()
            .len();
        self.0.seen.lock().unwrap().push(format!("{view:?} {n}"));
    }
    fn open_add(&self, ctx_json: String) {
        let url = parsed(&ctx_json)["url"].as_str().unwrap().to_string();
        self.0.seen.lock().unwrap().push(url);
    }
    fn select_links(&self, _: String) {}
    fn open_media(&self, _: String) {}
    fn captured(&self, _: String, _: String, _: String, _: bool) {}
}

#[test]
fn a_paired_browser_reaches_the_hooks() {
    let r = Rig::new();
    let hooks = Arc::new(Hooks {
        engine: OnceLock::new(),
        seen: Default::default(),
    });
    let _ = hooks.engine.set(r.engine.clone());
    let port = r
        .engine
        .start_bridge_on(0, Box::new(HookRef(hooks.clone())))
        .unwrap();
    let pairing = parsed(&r.engine.start_pairing());
    assert!(pairing["expiresAt"].as_i64().unwrap() > 0);

    let post = |path: &str, token: &str, body: Value| -> Value {
        let req = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}{path}"))
            .header("Origin", "chrome-extension://abc")
            .header("Authorization", format!("Bearer {token}"))
            .body(body.to_string());
        r.rt.block_on(async { parsed(&req.send().await.unwrap().text().await.unwrap()) })
    };
    let paired = post(
        "/v1/pair",
        "",
        json!({ "code": pairing["code"], "label": "Kiwi" }),
    );
    let token = paired["token"].as_str().unwrap();
    assert_eq!(
        post("/v1/open_app", token, json!({ "view": "settings" }))["ok"],
        true
    );
    assert_eq!(
        post("/v1/add", token, json!({ "url": "https://e.com/a.zip" }))["ok"],
        true
    );
    assert_eq!(
        *hooks.seen.lock().unwrap(),
        [r#"Some("settings") 0"#, "https://e.com/a.zip"]
    );
    assert_eq!(parsed(&r.engine.paired_browsers())[0]["label"], "Kiwi");
    r.engine.revoke_pairings();
    assert_eq!(r.engine.paired_browsers(), "[]");
    r.engine.stop_bridge();
}

#[test]
fn text_helpers() {
    let url = |t: &str| first_url(t.into());
    assert_eq!(
        url("Look: https://youtu.be/abc?t=1."),
        Some("https://youtu.be/abc?t=1".into())
    );
    assert_eq!(
        url("(see http://en.wikipedia.org/wiki/A_(b))"),
        Some("http://en.wikipedia.org/wiki/A_(b)".into())
    );
    assert_eq!(
        url("magnet:?xt=urn:btih:ab"),
        Some("magnet:?xt=urn:btih:ab".into())
    );
    assert_eq!(url("no link, https:// or ftp://x"), None);
    assert_eq!(
        check_checksum(format!(" {} ", "A".repeat(64))),
        Some("sha256".into())
    );
    assert_eq!(check_checksum("abc".into()), None);
}
