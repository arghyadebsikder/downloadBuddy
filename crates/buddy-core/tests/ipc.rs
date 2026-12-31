//! v0.3: the browser-facing protocol, talking to the real server over a real socket.
use buddy_core::ipc::{
    handlers::{Ctx, Hooks},
    protocol::*,
    server,
};
use buddy_core::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{tcp::OwnedWriteHalf, TcpStream},
};

#[derive(Default)]
struct Rec {
    captured: Mutex<Vec<(DownloadId, String, String, bool)>>,
    opened: Mutex<Vec<RequestContext>>,
    batches: Mutex<Vec<AddBatch>>,
    app_opened: Mutex<u32>,
    videos: Mutex<Vec<RequestContext>>,
    ask: Mutex<Vec<bool>>,
    picked: Mutex<Option<String>>,
}
impl Hooks for Rec {
    fn open_app(&self, _: Option<String>) {
        *self.app_opened.lock().unwrap() += 1;
    }
    fn open_media(&self, r: RequestContext) {
        self.videos.lock().unwrap().push(r);
    }
    fn pick_folder(&self, _start: Option<String>) -> Option<String> {
        self.picked.lock().unwrap().clone()
    }
    fn set_ask_before_download(&self, on: bool) {
        self.ask.lock().unwrap().push(on);
    }
    fn open_add(&self, r: RequestContext) {
        self.opened.lock().unwrap().push(r);
    }
    fn select_links(&self, b: AddBatch) {
        self.batches.lock().unwrap().push(b);
    }
    fn captured(&self, id: DownloadId, f: &str, b: &str, r: bool) {
        self.captured
            .lock()
            .unwrap()
            .push((id, f.into(), b.into(), r));
    }
}

struct Rig {
    base: String,
    engine: EngineHandle,
    rx: tokio::sync::broadcast::Receiver<Event>,
    hooks: Arc<Rec>,
    data: tempfile::TempDir,
    dl: tempfile::TempDir,
    port: u16,
    token: String,
    ipc: server::IpcHandle,
    cfg: Arc<Mutex<Config>>,
}

async fn rig(tweak: impl FnOnce(&mut Config)) -> Rig {
    let base = format!(
        "http://{}",
        test_server::serve(([127, 0, 0, 1], 0).into()).await
    );
    let (data, dl) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut c = Config {
        download_dir: dl.path().into(),
        category_folders: false,
        ask_before_download: false,
        min_segment: 256 * 1024,
        ..Default::default()
    };
    tweak(&mut c);
    let (engine, rx) = Engine::start(c.clone());
    let cfg = Arc::new(Mutex::new(c));
    let hooks = Arc::new(Rec::default());
    let ctx = Ctx::new(engine.clone(), cfg.clone(), hooks.clone());
    let ipc = server::serve(data.path(), ctx).await.unwrap();
    let info: Value =
        serde_json::from_str(&std::fs::read_to_string(data.path().join("ipc.json")).unwrap())
            .unwrap();
    Rig {
        base,
        engine,
        rx,
        hooks,
        data,
        dl,
        port: ipc.port,
        token: info["token"].as_str().unwrap().into(),
        ipc,
        cfg,
    }
}

struct Client {
    r: BufReader<tokio::net::tcp::OwnedReadHalf>,
    w: OwnedWriteHalf,
    n: u32,
}

impl Client {
    async fn connect(rig: &Rig, token: &str) -> Client {
        let s = TcpStream::connect(("127.0.0.1", rig.port)).await.unwrap();
        let (r, mut w) = s.into_split();
        w.write_all(
            format!(
                "{}\n",
                json!({ "auth": token, "origin": "chrome-extension://test/" })
            )
            .as_bytes(),
        )
        .await
        .unwrap();
        Client {
            r: BufReader::new(r),
            w,
            n: 0,
        }
    }
    async fn line(&mut self) -> Option<Value> {
        let mut s = String::new();
        let n = tokio::time::timeout(Duration::from_secs(10), self.r.read_line(&mut s))
            .await
            .expect("no reply in 10 s")
            .unwrap();
        (n > 0).then(|| serde_json::from_str(&s).unwrap())
    }
    async fn req(&mut self, kind: &str, payload: Value) -> Value {
        self.n += 1;
        let id = format!("m{}", self.n);
        self.w
            .write_all(
                format!(
                    "{}\n",
                    json!({ "v": 1, "id": id, "type": kind, "payload": payload })
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        loop {
            let v = self.line().await.expect("connection closed");
            if v["re"] == id {
                return v;
            }
        }
    }
}

fn ctx_for(url: &str) -> Value {
    json!({ "url": url, "userAgent": "TestBrowser/1", "incognito": false, "browser": "chrome" })
}

fn sha_of(size: u64, seed: u64) -> String {
    let mut buf = vec![0u8; size as usize];
    test_server::fill(seed, 0, 0, &mut buf);
    format!("{:x}", Sha256::digest(&buf))
}

fn file_sha(p: &Path) -> String {
    format!("{:x}", Sha256::digest(std::fs::read(p).unwrap()))
}

async fn wait_for(rig: &mut Rig, id: DownloadId, want: State) -> DownloadView {
    loop {
        if let Ok(Ok(Event::State(v))) =
            tokio::time::timeout(Duration::from_secs(40), rig.rx.recv()).await
        {
            if v.id == id && (v.state == want || v.state == State::Failed) {
                assert_eq!(v.state, want, "{:?}", v.error);
                return v;
            }
        }
    }
}

#[tokio::test]
async fn rejects_a_wrong_token_and_hello_works() {
    let rig = rig(|_| {}).await;
    let mut bad = Client::connect(&rig, "nope").await;
    assert!(
        bad.line().await.is_none(),
        "wrong token must be dropped without a reply"
    );

    let mut c = Client::connect(&rig, &rig.token).await;
    assert_eq!(c.line().await.unwrap()["ok"], true);
    let r = c
        .req(
            "hello",
            json!({ "extVersion": "0.3.0", "browser": "chrome", "protocol": 1 }),
        )
        .await;
    assert_eq!(r["ok"], true);
    assert_eq!(r["payload"]["protocol"], 1);
    assert_eq!(r["payload"]["defaults"]["minSizeBytes"], 1_048_576);
    assert!(r["payload"]["defaults"]["extensions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e == "zip"));

    let r = c
        .req(
            "hello",
            json!({ "extVersion": "9", "browser": "chrome", "protocol": 2 }),
        )
        .await;
    assert_eq!(r["error"]["code"], "E_PROTOCOL");
    let r = c.req("nonsense", json!({})).await;
    assert_eq!(r["error"]["code"], "E_UNKNOWN_TYPE");
}

#[tokio::test]
async fn capture_accepts_files_and_rejects_everything_else() {
    let mut rig = rig(|_| {}).await;
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await;

    // a real file: accepted, downloaded, toast hook fired
    let r = c
        .req(
            "capture",
            ctx_for(&format!(
                "{}/file/2000000?seed=5&disposition=cap.bin",
                rig.base
            )),
        )
        .await;
    assert_eq!(r["payload"]["accepted"], true, "{r}");
    let id: DownloadId = r["payload"]["downloadId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let v = wait_for(&mut rig, id, State::Completed).await;
    assert_eq!(
        file_sha(&rig.dl.path().join(&v.file_name)),
        sha_of(2_000_000, 5)
    );
    assert_eq!(v.source.as_deref(), Some("chrome"));
    assert_eq!(rig.hooks.captured.lock().unwrap().len(), 1);

    // an HTML page: not a file
    let r = c
        .req("capture", ctx_for(&format!("{}/page", rig.base)))
        .await;
    assert_eq!(r["payload"]["accepted"], false);
    assert_eq!(r["payload"]["code"], "E_PROBE_HTML");

    // POST-only link: our GET fails, so the browser keeps it
    let r = c
        .req("capture", ctx_for(&format!("{}/post-only/1000", rig.base)))
        .await;
    assert_eq!(r["payload"]["accepted"], false);
    assert_eq!(r["payload"]["code"], "E_PROBE_FAILED");

    // the browser didn't know the size and the file is small: it stays with the browser
    let r = c
        .req(
            "capture",
            ctx_for(&format!(
                "{}/file/20000?seed=9&disposition=tiny.dat",
                rig.base
            )),
        )
        .await;
    assert_eq!(r["payload"]["accepted"], false);
    assert_eq!(r["payload"]["code"], "E_TOO_SMALL");
    // ...unless its type is on the list
    let r = c
        .req(
            "capture",
            ctx_for(&format!(
                "{}/file/20000?seed=9&disposition=tiny.zip",
                rig.base
            )),
        )
        .await;
    assert_eq!(r["payload"]["accepted"], true, "{r}");

    // not a web address
    let r = c.req("capture", ctx_for("file:///etc/passwd")).await;
    assert_eq!(r["error"]["code"], "E_BAD_REQUEST");
    let r = c.req("capture", ctx_for("ftp://x/y")).await;
    assert_eq!(r["error"]["code"], "E_BAD_REQUEST");
    let mut bad = ctx_for(&format!("{}/file/10", rig.base));
    bad["userAgent"] = json!("evil\r\nX-Injected: 1");
    assert_eq!(
        c.req("capture", bad).await["error"]["code"],
        "E_BAD_REQUEST"
    );
}

#[tokio::test]
async fn login_protected_downloads_need_the_cookies() {
    let mut rig = rig(|_| {}).await;
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await;
    let url = format!("{}/secret/1500000?seed=6&disposition=private.bin", rig.base);

    let r = c.req("capture", ctx_for(&url)).await;
    assert_eq!(
        r["payload"]["accepted"], false,
        "without the cookie the server says 403 and the browser keeps the download"
    );

    let mut with = ctx_for(&url);
    with["cookies"] = json!("theme=dark; session=ok");
    with["referrer"] = json!("http://example.com/files");
    let r = c.req("capture", with).await;
    assert_eq!(r["payload"]["accepted"], true, "{r}");
    let id: DownloadId = r["payload"]["downloadId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let v = wait_for(&mut rig, id, State::Completed).await;
    assert_eq!(
        file_sha(&rig.dl.path().join(&v.file_name)),
        sha_of(1_500_000, 6)
    );
    // cookies are not kept once the download is done
    let d = rig.engine.details(id).await.unwrap();
    assert!(d.view.source.is_some());
}

#[tokio::test]
async fn capturing_an_expired_link_again_continues_the_old_download() {
    let mut rig = rig(|_| {}).await;
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await;
    let size = 5 * 1024 * 1024;
    let id = rig
        .engine
        .add(AddRequest { url: format!("{}/file/{size}?seed=8&throttle=400k&drop_after=300k&expire_after=1.5s&disposition=again.bin", rig.base), connections: Some(2), start: true, ..Default::default() })
        .await
        .unwrap();
    loop {
        if let Ok(Event::State(v)) = rig.rx.recv().await {
            if v.id == id && v.state == State::LinkExpired {
                break;
            }
        }
    }
    // the user clicks the (new) link in the browser again
    let r = c
        .req(
            "capture",
            ctx_for(&format!(
                "{}/file/{size}?seed=8&disposition=again.bin&fresh=1",
                rig.base
            )),
        )
        .await;
    assert_eq!(r["payload"]["accepted"], true, "{r}");
    assert_eq!(r["payload"]["refreshed"], true);
    assert_eq!(r["payload"]["downloadId"], id.to_string());
    let v = wait_for(&mut rig, id, State::Completed).await;
    assert_eq!(file_sha(&rig.dl.path().join(&v.file_name)), sha_of(size, 8));
    assert_eq!(
        rig.engine.list().await.len(),
        1,
        "no second download was created"
    );
}

#[tokio::test]
async fn add_add_batch_status_and_open_app() {
    let rig = rig(|_| {}).await;
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await;

    assert_eq!(c.req("add", ctx_for("http://h/x.zip")).await["ok"], true);
    assert_eq!(rig.hooks.opened.lock().unwrap().len(), 1);

    let links: Vec<_> = (0..10)
        .map(|i| json!({ "url": format!("http://h/{i}.zip"), "text": format!("file {i}") }))
        .chain([json!({ "url": "javascript:alert(1)", "text": "x" })])
        .collect();
    assert_eq!(
        c.req(
            "add_batch",
            json!({ "links": links, "userAgent": "UA", "browser": "firefox" })
        )
        .await["ok"],
        true
    );
    assert_eq!(
        rig.hooks.batches.lock().unwrap()[0].links.len(),
        10,
        "non-web links are dropped"
    );

    let too_many: Vec<_> = (0..5001)
        .map(|i| json!({ "url": format!("http://h/{i}") }))
        .collect();
    assert_eq!(
        c.req("add_batch", json!({ "links": too_many })).await["error"]["code"],
        "E_BAD_REQUEST"
    );
    assert_eq!(
        c.req("add_batch", json!({ "links": [{ "url": "mailto:a@b" }] }))
            .await["error"]["code"],
        "E_BAD_REQUEST"
    );

    assert_eq!(
        c.req("open_app", json!({ "view": "settings" })).await["ok"],
        true
    );
    assert_eq!(*rig.hooks.app_opened.lock().unwrap(), 1);

    let s = c.req("get_status", json!({})).await;
    assert_eq!(s["payload"]["active"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn status_is_pushed_while_subscribed_and_settings_changes_are_pushed() {
    let rig = rig(|_| {}).await;
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await;
    rig.engine
        .add(AddRequest {
            url: format!("{}/file/20000000?seed=1&throttle=1m", rig.base),
            start: true,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(c.req("subscribe_status", json!({})).await["ok"], true);
    let mut saw_active = false;
    for _ in 0..8 {
        let v = c.line().await.unwrap();
        if v["type"] == "status" && !v["payload"]["active"].as_array().unwrap().is_empty() {
            saw_active = true;
            break;
        }
    }
    assert!(
        saw_active,
        "a status push with the running download should arrive"
    );

    let mut cfg = rig.cfg.lock().unwrap().clone();
    cfg.capture_min_size = 5_000_000;
    rig.ipc.settings_changed(&cfg);
    loop {
        let v = c.line().await.unwrap();
        if v["type"] == "settings_changed" {
            assert_eq!(v["payload"]["minSizeBytes"], 5_000_000);
            break;
        }
    }
    let _ = &rig.data;
}

#[tokio::test]
async fn ask_before_starting_opens_the_add_dialog_but_still_accepts() {
    let rig = rig(|c| c.ask_before_download = true).await;
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await;
    let r = c
        .req(
            "capture",
            ctx_for(&format!("{}/file/2000000?seed=2", rig.base)),
        )
        .await;
    assert_eq!(r["payload"]["accepted"], true);
    assert!(r["payload"]["downloadId"].is_null());
    assert_eq!(rig.hooks.opened.lock().unwrap().len(), 1);
    assert!(
        rig.engine.list().await.is_empty(),
        "nothing starts until the user confirms"
    );
}

#[tokio::test]
async fn video_requests_open_the_media_dialog_and_report_what_a_link_is() {
    let rig = rig(|_| {}).await;
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await;
    let url = format!("{}/hls/vod/master.m3u8", rig.base);
    assert_eq!(c.req("media_grab", ctx_for(&url)).await["ok"], true);
    assert_eq!(rig.hooks.videos.lock().unwrap()[0].url, url);
    assert_eq!(
        c.req("media_grab", ctx_for("file:///etc/passwd")).await["ok"],
        false
    );
    let r = c.req("media_check", ctx_for(&url)).await;
    assert_eq!(r["payload"]["kind"], "stream", "{r}");
    let r = c
        .req(
            "media_check",
            ctx_for(&format!("{}/hls/drm/master.m3u8", rig.base)),
        )
        .await;
    assert_eq!(r["payload"]["kind"], "protected", "{r}");
}

#[tokio::test]
async fn a_preview_answers_with_what_the_page_says_or_with_nulls() {
    let rig = rig(|_| {}).await;
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await;
    let mut ctx = ctx_for(&format!("{}/og", rig.base));
    ctx["cookies"] = json!("a=1");
    let r = c.req("media_preview", ctx).await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        r["payload"],
        json!({ "title": "Clip & TestBrowser/1 a=1", "uploader": null,
                "thumbnail": "https://img.invalid/t.jpg", "class": "other" })
    );
    // A page that can't be reached is still an answer.
    let r = c
        .req("media_preview", ctx_for("http://127.0.0.1:1/watch"))
        .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        r["payload"],
        json!({ "title": null, "uploader": null, "thumbnail": null, "class": "other" })
    );
    let r = c.req("media_preview", ctx_for("file:///etc/passwd")).await;
    assert_eq!(r["error"]["code"], "E_BAD_REQUEST");
}

#[tokio::test]
async fn magnet_links_and_torrent_files_open_the_add_dialog() {
    let rig = rig(|_| {}).await;
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await.unwrap();

    let magnet = "magnet:?xt=urn:btih:0123456789012345678901234567890123456789";
    let r = c.req("add", ctx_for(magnet)).await;
    assert_eq!(r["ok"], true, "{r}");
    // Only "add" takes them: there is nothing to capture.
    assert_eq!(c.req("capture", ctx_for(magnet)).await["ok"], false);

    let url = format!("{}/file/2000?disposition=film.torrent", rig.base);
    let r = c.req("capture", ctx_for(&url)).await;
    assert_eq!(r["payload"]["accepted"], true, "{r}");
    assert!(r["payload"].get("downloadId").is_none());
    let opened: Vec<String> = rig
        .hooks
        .opened
        .lock()
        .unwrap()
        .iter()
        .map(|o| o.url.clone())
        .collect();
    assert_eq!(opened, [magnet, url.as_str()]);
    assert_eq!(
        rig.hooks.opened.lock().unwrap()[1].mime.as_deref(),
        Some("application/x-bittorrent"),
        "the dialog can tell from the type"
    );
    assert!(rig.engine.list().await.is_empty());
}

#[tokio::test]
async fn the_browser_dialog_can_probe_choose_later_and_skip_the_apps_question() {
    // The app would ask first (Add dialog); the browser's own dialog already did.
    let mut rig = rig(|c| {
        c.ask_before_download = true;
        c.category_folders = true;
    })
    .await;
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await;
    let url = format!("{}/file/3000000?seed=4&disposition=pack.zip", rig.base);

    // what the dialog shows: the server's name, the size, the folder it will land in
    let r = c.req("probe", ctx_for(&url)).await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["payload"]["fileName"], "pack.zip");
    assert_eq!(r["payload"]["size"], 3_000_000);
    assert_eq!(r["payload"]["resumable"], true);
    let folder = std::path::PathBuf::from(r["payload"]["folder"].as_str().unwrap());
    assert_eq!(folder, rig.dl.path().join("Compressed"));

    // not yet confirmed: the app opens its own Add dialog and nothing is added
    let r = c.req("capture", ctx_for(&url)).await;
    assert_eq!(r["payload"]["accepted"], true);
    assert!(r["payload"]["downloadId"].is_null());
    assert!(rig.engine.list().await.is_empty());

    // confirmed in the browser, "Download later": added, but paused
    let mut later = ctx_for(&url);
    later["confirmed"] = json!(true);
    later["start"] = json!(false);
    later["fileName"] = json!("renamed.zip");
    let r = c.req("capture", later).await;
    assert_eq!(r["payload"]["accepted"], true, "{r}");
    let id: DownloadId = r["payload"]["downloadId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let list = rig.engine.list().await;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].state, State::Paused);
    assert_eq!(list[0].file_name, "renamed.zip");

    // confirmed, start now: downloads into the Compressed folder
    let mut now = ctx_for(&url);
    now["confirmed"] = json!(true);
    now["fileName"] = json!("now.zip");
    let r = c.req("capture", now).await;
    let id2: DownloadId = r["payload"]["downloadId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let v = wait_for(&mut rig, id2, State::Completed).await;
    assert_eq!(v.file_name, "now.zip");
    assert!(rig.dl.path().join("Compressed/now.zip").is_file());
    let _ = id;
}

#[tokio::test]
async fn a_video_page_can_be_added_with_a_chosen_quality() {
    let rig = rig(|c| c.category_folders = true).await;
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await;
    let mut m = ctx_for("https://video.example/watch/42");
    m["preset"] = json!("p720");
    m["title"] = json!("My: clip?");
    m["start"] = json!(false);
    let r = c.req("media_add", m).await;
    assert_eq!(r["ok"], true, "{r}");
    let list = rig.engine.list().await;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].kind, Kind::Media);
    assert!(list[0].file_name.ends_with(".mp4"), "{}", list[0].file_name);
    assert_eq!(list[0].state, State::Paused);
    // a page that isn't a web address is refused
    let r = c.req("media_add", ctx_for("file:///x")).await;
    assert_eq!(r["error"]["code"], "E_BAD_REQUEST");
}

#[tokio::test]
async fn the_browser_window_follows_the_apps_ask_setting_and_can_turn_it_off() {
    let rig = rig(|c| c.ask_before_download = true).await;
    let mut c = Client::connect(&rig, &rig.token).await;
    let hello = c.line().await.unwrap();
    let _ = hello;
    let r = c
        .req(
            "hello",
            json!({ "extVersion": "1", "browser": "chrome", "protocol": PROTOCOL }),
        )
        .await;
    assert_eq!(r["payload"]["defaults"]["askBeforeDownload"], true, "{r}");
    // "Don't ask again" in the browser's window
    let r = c
        .req("set_pref", json!({ "askBeforeDownload": false }))
        .await;
    assert_eq!(r["ok"], true);
    assert_eq!(*rig.hooks.ask.lock().unwrap(), vec![false]);
    // the app's Settings screen changing it reaches the browser
    let mut cfg = rig.cfg.lock().unwrap().clone();
    cfg.ask_before_download = false;
    rig.ipc.settings_changed(&cfg);
    loop {
        let v = c.line().await.unwrap();
        if v["type"] == "settings_changed" {
            assert_eq!(v["payload"]["askBeforeDownload"], false);
            break;
        }
    }
}

#[tokio::test]
async fn the_probe_says_when_the_file_is_taken_and_replace_removes_the_old_one() {
    let mut rig = rig(|c| c.ask_before_download = false).await;
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await;
    let url = format!("{}/file/1500000?seed=9&disposition=taken.zip", rig.base);
    let r = c.req("probe", ctx_for(&url)).await;
    assert_eq!(r["payload"]["exists"], false, "{r}");
    std::fs::write(rig.dl.path().join("taken.zip"), b"old").unwrap();
    let r = c.req("probe", ctx_for(&url)).await;
    assert_eq!(r["payload"]["exists"], true, "{r}");

    // Without a choice the old file is kept and the new one gets another name.
    let mut keep = ctx_for(&url);
    keep["confirmed"] = json!(true);
    keep["fileName"] = json!("taken.zip");
    let r = c.req("capture", keep).await;
    let id: DownloadId = r["payload"]["downloadId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let v = wait_for(&mut rig, id, State::Completed).await;
    assert_eq!(v.file_name, "taken 1.zip");
    assert_eq!(
        std::fs::read(rig.dl.path().join("taken.zip")).unwrap(),
        b"old"
    );

    // Replace: the old file goes and the name is reused.
    let mut rep = ctx_for(&url);
    rep["confirmed"] = json!(true);
    rep["fileName"] = json!("taken.zip");
    rep["replaceExisting"] = json!(true);
    let r = c.req("capture", rep).await;
    let id: DownloadId = r["payload"]["downloadId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let v = wait_for(&mut rig, id, State::Completed).await;
    assert_eq!(v.file_name, "taken.zip");
    assert_eq!(
        std::fs::metadata(rig.dl.path().join("taken.zip"))
            .unwrap()
            .len(),
        1_500_000
    );
}

#[tokio::test]
async fn a_folder_picked_in_the_browser_window_is_used_as_it_is() {
    let mut rig = rig(|c| c.category_folders = true).await;
    let elsewhere = tempfile::tempdir().unwrap();
    *rig.hooks.picked.lock().unwrap() = Some(elsewhere.path().to_string_lossy().into_owned());
    let mut c = Client::connect(&rig, &rig.token).await;
    c.line().await;
    let r = c
        .req(
            "pick_folder",
            json!({ "start": rig.dl.path().to_string_lossy() }),
        )
        .await;
    assert_eq!(
        r["payload"]["folder"],
        elsewhere.path().to_string_lossy().as_ref(),
        "{r}"
    );

    let url = format!("{}/file/1500000?seed=3&disposition=pick.zip", rig.base);
    let mut ctx = ctx_for(&url);
    ctx["dir"] = json!(elsewhere.path().to_string_lossy());
    // the probe shows that folder, with no Compressed subfolder
    let r = c.req("probe", ctx.clone()).await;
    assert_eq!(
        r["payload"]["folder"],
        elsewhere.path().to_string_lossy().as_ref(),
        "{r}"
    );
    assert_eq!(r["payload"]["exists"], false);
    ctx["confirmed"] = json!(true);
    let r = c.req("capture", ctx).await;
    let id: DownloadId = r["payload"]["downloadId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    wait_for(&mut rig, id, State::Completed).await;
    assert!(elsewhere.path().join("pick.zip").is_file());

    // A relative or odd folder is ignored: the normal download folder is used.
    let mut bad = ctx_for(&url);
    bad["dir"] = json!("..\\..\\somewhere");
    let r = c.req("probe", bad).await;
    assert_eq!(
        r["payload"]["folder"],
        rig.dl.path().join("Compressed").to_string_lossy().as_ref(),
        "{r}"
    );
}
