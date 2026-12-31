//! Desktop shell: thin Tauri commands around buddy-core, an event forwarder, tray and window handling.
use buddy_core::ipc::{
    handlers::{headers_of, Ctx, Hooks},
    protocol::{AddBatch, RequestContext},
    server::IpcHandle,
};
use buddy_core::*;
use serde::Serialize;
use serde_json::json;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    window::{ProgressBarState, ProgressBarStatus},
    AppHandle, Emitter, Manager, State as TState, WindowEvent,
};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_opener::OpenerExt;

mod system;
mod update;

struct App {
    engine: EngineHandle,
    cfg: Arc<Mutex<Config>>,
    data_dir: PathBuf,
    ipc: Mutex<Option<IpcHandle>>,
    ctx: Arc<Ctx>,
    /// A magnet link or .torrent file the app was started with, until the window asks for it.
    opened: Mutex<Option<String>>,
    /// Request headers a browser sent with a web link, for fetching a .torrent behind a sign-in.
    link_headers: Mutex<HashMap<String, Vec<(String, String)>>>,
    /// Bumped to cancel a pending "sleep / shut down when done".
    finish_round: std::sync::atomic::AtomicU64,
    /// What the "download finished" window lists, and whether it is about to open.
    finished: Mutex<Vec<Finished>>,
    finished_pending: std::sync::atomic::AtomicBool,
}

/// One line of the window that opens when downloads finish (or fail).
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Finished {
    id: DownloadId,
    file_name: String,
    size: Option<u64>,
    dir: String,
    /// How long it ran, in seconds.
    seconds: u64,
    ok: bool,
    error: Option<String>,
}

/// What browser requests do inside the window.
struct UiHooks(AppHandle);

impl Hooks for UiHooks {
    fn open_app(&self, view: Option<String>) {
        show_main(&self.0);
        let _ = self.0.emit("buddy://navigate", json!({ "view": view }));
    }
    fn open_add(&self, req: RequestContext) {
        let headers = headers_of(
            req.cookies.as_deref(),
            req.referrer.as_deref(),
            &req.user_agent,
        );
        let app = self.0.state::<App>();
        app.link_headers
            .lock()
            .unwrap()
            .insert(req.url.clone(), headers);
        show_main(&self.0);
        let _ = self.0.emit("buddy://open-add", req);
    }
    fn select_links(&self, batch: AddBatch) {
        show_main(&self.0);
        let _ = self.0.emit("buddy://select-links", batch);
    }
    fn open_media(&self, req: RequestContext) {
        show_main(&self.0);
        let _ = self.0.emit("buddy://open-media", req);
    }
    fn set_ask_before_download(&self, on: bool) {
        let app = self.0.state::<App>();
        let mut c = app.cfg.lock().unwrap().clone();
        c.ask_before_download = on;
        if let Err(e) = apply_settings(&self.0, &app, c) {
            eprintln!("couldn't save the setting: {}", e.message);
        }
    }
    fn pick_folder(&self, start: Option<String>) -> Option<String> {
        use tauri_plugin_dialog::DialogExt;
        let mut d = self.0.dialog().file();
        if let Some(s) = start.filter(|s| !s.is_empty()) {
            d = d.set_directory(s);
        }
        d.blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned())
    }
    fn captured(&self, id: DownloadId, file_name: &str, browser: &str, refreshed: bool) {
        let _ = self.0.emit(
            "buddy://captured",
            json!({ "id": id, "fileName": file_name, "browser": browser, "refreshed": refreshed }),
        );
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BrowserRow {
    #[serde(flatten)]
    b: registrar::BrowserStatus,
    /// The extension said hello during this run.
    extension_seen: bool,
}

fn browser_rows(app: &App) -> Vec<BrowserRow> {
    let seen = app.ctx.seen_browsers();
    registrar::check_hosts(&app.data_dir, &registrar::host_exe())
        .into_iter()
        .map(|b| BrowserRow {
            extension_seen: seen.iter().any(|s| s == b.id),
            b,
        })
        .filter(|r| r.b.installed || r.extension_seen)
        .collect()
}

#[tauri::command]
fn check_browsers(app: TState<'_, App>) -> Vec<BrowserRow> {
    browser_rows(&app)
}

/// Re-runs the host registration (the "Repair integration" button).
#[tauri::command]
fn repair_integration(app: TState<'_, App>) -> Vec<BrowserRow> {
    registrar::register_hosts(&app.data_dir, &registrar::host_exe());
    browser_rows(&app)
}

#[derive(Serialize)]
struct CmdErr {
    code: String,
    message: String,
}

impl From<BuddyError> for CmdErr {
    fn from(e: BuddyError) -> Self {
        Self {
            code: e.code(),
            message: e.message(),
        }
    }
}

type R<T> = Result<T, CmdErr>;

fn err(code: &str, message: impl Into<String>) -> CmdErr {
    CmdErr {
        code: code.into(),
        message: message.into(),
    }
}

#[tauri::command]
async fn probe_url(
    app: TState<'_, App>,
    url: String,
    headers: Option<Vec<(String, String)>>,
    dir: Option<String>,
) -> R<ProbeInfo> {
    let dir = dir
        .map(PathBuf::from)
        .unwrap_or_else(|| app.cfg.lock().unwrap().download_dir.clone());
    Ok(app
        .engine
        .probe(&url, &headers.unwrap_or_default(), &dir)
        .await?)
}

#[tauri::command]
async fn add_download(app: TState<'_, App>, req: AddRequest) -> R<String> {
    Ok(app.engine.add(req).await?.to_string())
}

// ---------- video sites ----------

/// Whether a link leads to a video site, from the address alone: its window then opens at once.
#[tauri::command]
fn link_class(url: String) -> media::sites::LinkClass {
    media::sites::classify(&url)
}

/// Title and picture, to show while `media_resolve` works.
#[tauri::command]
async fn media_preview(
    app: TState<'_, App>,
    url: String,
    headers: Option<Vec<(String, String)>>,
) -> R<media::preview::Preview> {
    Ok(app
        .engine
        .preview(&url, &headers.unwrap_or_default())
        .await?)
}

/// Gets yt-dlp started before there is a link for it. Returns at once.
#[tauri::command]
async fn media_warm(app: TState<'_, App>) -> R<()> {
    app.engine.warm_media();
    Ok(())
}

/// Bytes free on the drive that holds `dir`.
#[tauri::command]
async fn free_space(dir: String) -> Option<u64> {
    // A network drive that has gone away takes seconds to say so.
    tauri::async_runtime::spawn_blocking(move || diskspace::free_space(dir.as_ref()))
        .await
        .ok()
        .flatten()
}

#[tauri::command]
async fn media_resolve(
    app: TState<'_, App>,
    url: String,
    headers: Option<Vec<(String, String)>>,
    playlist: Option<bool>,
) -> R<media::resolver::Resolution> {
    Ok(app
        .engine
        .resolve(
            &url,
            &headers.unwrap_or_default(),
            playlist.unwrap_or(false),
        )
        .await?)
}

/// One video from a page, saved with yt-dlp.
#[tauri::command]
async fn media_add(
    app: TState<'_, App>,
    url: String,
    spec: media::ytdlp::MediaSpec,
    headers: Option<Vec<(String, String)>>,
    dir: Option<String>,
    source: Option<String>,
) -> R<String> {
    let req = media::resolver::media_request(
        &url,
        spec,
        dir.map(PathBuf::from),
        headers.unwrap_or_default(),
        source,
    );
    Ok(app.engine.add(req).await?.to_string())
}

/// Many videos (a playlist's chosen entries), each its own download.
#[tauri::command]
async fn media_add_playlist(
    app: TState<'_, App>,
    entries: Vec<(String, String)>,
    spec: media::ytdlp::MediaSpec,
    headers: Option<Vec<(String, String)>>,
    dir: Option<String>,
    source: Option<String>,
) -> R<Vec<String>> {
    let mut ids = vec![];
    for (url, title) in entries {
        let s = media::ytdlp::MediaSpec {
            title: Some(title),
            ..spec.clone()
        };
        let req = media::resolver::media_request(
            &url,
            s,
            dir.clone().map(PathBuf::from),
            headers.clone().unwrap_or_default(),
            source.clone(),
        );
        ids.push(app.engine.add(req).await?.to_string());
    }
    Ok(ids)
}

/// An HLS or DASH link.
#[tauri::command]
async fn stream_add(
    app: TState<'_, App>,
    url: String,
    spec: stream::StreamSpec,
    headers: Option<Vec<(String, String)>>,
    dir: Option<String>,
    source: Option<String>,
) -> R<String> {
    let req = media::resolver::stream_request(
        &url,
        spec,
        dir.map(PathBuf::from),
        headers.unwrap_or_default(),
        source,
    );
    Ok(app.engine.add(req).await?.to_string())
}

#[tauri::command]
fn stop_recording(app: TState<'_, App>, id: DownloadId) -> R<()> {
    Ok(app.engine.stop_recording(id)?)
}

#[tauri::command]
async fn tools_status(app: TState<'_, App>) -> R<Vec<media::tools::ToolStatus>> {
    Ok(app.engine.tools_status().await)
}

/// Downloads and verifies one helper program; progress arrives as `buddy://tools` events.
#[tauri::command]
async fn tools_install(
    handle: AppHandle,
    app: TState<'_, App>,
    tool: String,
) -> R<Vec<media::tools::ToolStatus>> {
    let t = media::tools::Tool::parse(&tool).ok_or_else(|| err("E_TOOL", "Unknown tool."))?;
    let h = handle.clone();
    let name = tool.clone();
    let last = std::sync::atomic::AtomicU64::new(0);
    let result = app
        .engine
        .install_tool(t, &move |done, total| {
            // at most ~10 events a second
            let step = done / 100_000;
            if last.swap(step, std::sync::atomic::Ordering::Relaxed) != step || Some(done) == total
            {
                let _ = h.emit(
                    "buddy://tools",
                    json!({ "tool": name, "done": done, "total": total }),
                );
            }
        })
        .await;
    let _ = handle.emit("buddy://tools", json!({ "tool": tool, "finished": true, "error": result.as_ref().err().map(|e| e.message()) }));
    result?;
    Ok(app.engine.tools_status().await)
}

// ---------- torrents ----------

#[tauri::command]
async fn torrent_info(app: TState<'_, App>, source: String) -> R<torrent::TorrentInfo> {
    let headers = app.link_headers.lock().unwrap().get(source.trim()).cloned();
    let s = system::torrent_source(&source, &headers.unwrap_or_default())
        .await
        .map_err(|m| err("E_TORRENT", m))?;
    Ok(app.engine.torrent_info(s).await?)
}

#[tauri::command]
async fn torrent_add(
    app: TState<'_, App>,
    info: torrent::TorrentInfo,
    files: Option<Vec<usize>>,
    dir: Option<String>,
) -> R<String> {
    let req = torrent::request(&info, files, vec![], dir.map(PathBuf::from), None);
    Ok(app.engine.add(req).await?.to_string())
}

/// What the app was opened with (a magnet link or .torrent file), once.
#[tauri::command]
fn take_opened(app: TState<'_, App>) -> Option<String> {
    app.opened.lock().unwrap().take()
}

#[tauri::command]
fn cancel_finish(app: TState<'_, App>) {
    app.finish_round
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

#[tauri::command]
fn stop_seeding(app: TState<'_, App>, ids: Vec<DownloadId>) -> R<()> {
    Ok(app.engine.stop_seeding(ids)?)
}

#[tauri::command]
fn pause(app: TState<'_, App>, ids: Vec<DownloadId>) -> R<()> {
    Ok(app.engine.pause(ids)?)
}

#[tauri::command]
fn resume(app: TState<'_, App>, ids: Vec<DownloadId>) -> R<()> {
    Ok(app.engine.resume(ids)?)
}

#[tauri::command]
fn start_now(app: TState<'_, App>, ids: Vec<DownloadId>) -> R<()> {
    Ok(app.engine.start_now(ids)?)
}

#[tauri::command]
fn reorder(app: TState<'_, App>, ids: Vec<DownloadId>, before: Option<DownloadId>) -> R<()> {
    Ok(app.engine.reorder(ids, before)?)
}

/// `id` None = the global limit (saved in settings); otherwise this download only.
#[tauri::command]
fn set_speed_limit(app: TState<'_, App>, id: Option<DownloadId>, rate: Option<u64>) -> R<Config> {
    app.engine.set_speed_limit(id, rate)?;
    let mut cfg = app.cfg.lock().unwrap();
    if id.is_none() {
        cfg.speed_limit = rate;
        let _ = cfg.save(&app.data_dir.join("settings.json"));
    }
    Ok(cfg.clone())
}

#[tauri::command]
async fn get_details(app: TState<'_, App>, id: DownloadId) -> R<Option<DownloadDetails>> {
    Ok(app.engine.details(id).await)
}

/// Checks a fresh link against the stalled download and, if it matches, continues with it.
#[tauri::command]
async fn refresh_link(
    app: TState<'_, App>,
    id: DownloadId,
    url: String,
    headers: Option<Vec<(String, String)>>,
    force: Option<bool>,
) -> R<RefreshOutcome> {
    Ok(app
        .engine
        .refresh_link(
            id,
            &url,
            headers.unwrap_or_default(),
            force.unwrap_or(false),
        )
        .await?)
}

#[tauri::command]
fn remove(app: TState<'_, App>, ids: Vec<DownloadId>, delete_file: bool) -> R<()> {
    Ok(app.engine.remove(ids, delete_file)?)
}

#[tauri::command]
async fn list_downloads(app: TState<'_, App>) -> R<Vec<DownloadView>> {
    Ok(app.engine.list().await)
}

async fn path_of(app: &App, id: DownloadId) -> R<PathBuf> {
    let v = app
        .engine
        .list()
        .await
        .into_iter()
        .find(|v| v.id == id)
        .ok_or_else(|| err("E_NOT_FOUND", "That download is no longer in the list."))?;
    Ok(v.dir.join(v.file_name))
}

#[tauri::command]
async fn open_file(handle: AppHandle, app: TState<'_, App>, id: DownloadId) -> R<()> {
    let p = path_of(&app, id).await?;
    handle
        .opener()
        .open_path(p.to_string_lossy(), None::<&str>)
        .map_err(|e| err("E_OPEN", format!("Couldn't open the file: {e}")))
}

#[tauri::command]
async fn show_in_folder(handle: AppHandle, app: TState<'_, App>, id: DownloadId) -> R<()> {
    let p = path_of(&app, id).await?;
    handle
        .opener()
        .reveal_item_in_dir(p)
        .map_err(|e| err("E_OPEN", format!("Couldn't open the folder: {e}")))
}

#[tauri::command]
fn get_settings(app: TState<'_, App>) -> Config {
    app.cfg.lock().unwrap().clone()
}

/// Checks, saves and applies new settings everywhere: the engine, autostart, the browsers and
/// every window of the app.
fn apply_settings(handle: &AppHandle, app: &App, settings: Config) -> R<Config> {
    let mut c = Config {
        data_dir: Some(app.data_dir.clone()),
        ..settings
    };
    c.validate().map_err(|m| err("E_SETTINGS", m))?;
    c.save(&app.data_dir.join("settings.json"))
        .map_err(|e| err("E_SETTINGS", format!("Couldn't save settings: {e}")))?;
    app.engine.set_config(c.clone())?;
    system::set_autostart(handle, c.start_with_system);
    *app.cfg.lock().unwrap() = c.clone();
    if let Some(ipc) = app.ipc.lock().unwrap().as_ref() {
        ipc.settings_changed(&c); // browsers pick up changes made here
    }
    let _ = handle.emit("buddy://settings", &c);
    Ok(c)
}

#[tauri::command]
fn set_settings(handle: AppHandle, app: TState<'_, App>, settings: Config) -> R<Config> {
    apply_settings(&handle, &app, settings)
}

// ---------- the "download finished" window ----------

#[tauri::command]
fn finished_items(app: TState<'_, App>) -> Vec<Finished> {
    app.finished.lock().unwrap().clone()
}

#[tauri::command]
fn close_finished(handle: AppHandle, app: TState<'_, App>) {
    app.finished.lock().unwrap().clear();
    if let Some(w) = handle.get_webview_window("finished") {
        let _ = w.close();
    }
}

/// Queues a line for the window. Several downloads that end within a moment share one window.
fn note_finished(app: &AppHandle, v: &DownloadView, ok: bool, seconds: u64) {
    use std::sync::atomic::Ordering::SeqCst;
    let st = app.state::<App>();
    if !st.cfg.lock().unwrap().show_finished_window {
        return;
    }
    st.finished.lock().unwrap().push(Finished {
        id: v.id,
        file_name: v.file_name.clone(),
        size: v.size,
        dir: v.dir.to_string_lossy().into_owned(),
        seconds,
        ok,
        error: v.error.as_ref().map(|e| e.message.clone()),
    });
    if st.finished_pending.swap(true, SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
        app.state::<App>().finished_pending.store(false, SeqCst);
        show_finished(&app);
    });
}

fn show_finished(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("finished") {
        let _ = app.emit_to("finished", "buddy://finished", ());
        let _ = w.show();
        return;
    }
    let (w, h) = (440.0, 280.0);
    let mut b = tauri::WebviewWindowBuilder::new(
        app,
        "finished",
        tauri::WebviewUrl::App("index.html".into()),
    )
    .title("Download Buddy")
    .inner_size(w, h)
    .resizable(false)
    .maximizable(false)
    .minimizable(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .focused(false);
    // Bottom right of the screen, above the taskbar, like IDM's.
    if let Ok(Some(m)) = app.primary_monitor() {
        let s = m.scale_factor();
        let (size, pos) = (m.size(), m.position());
        let x = pos.x as f64 / s + size.width as f64 / s - w - 16.0;
        let y = pos.y as f64 / s + size.height as f64 / s - h - 72.0;
        b = b.position(x.max(0.0), y.max(0.0));
    }
    if let Err(e) = b.build() {
        eprintln!("couldn't open the finished window: {e}");
    }
}

// ---------- copied links ----------

/// Is this copied text a link to a file worth offering to download?
fn download_link(text: &str, extensions: &[String]) -> Option<String> {
    let t = text.trim();
    if t.is_empty() || t.len() > 4096 || t.chars().any(char::is_whitespace) {
        return None;
    }
    if t.starts_with("magnet:?") {
        return Some(t.into());
    }
    if !(t.starts_with("http://") || t.starts_with("https://")) {
        return None;
    }
    let path = t.split(['?', '#']).next().unwrap_or(t);
    let ext = path
        .rsplit('/')
        .next()?
        .rsplit_once('.')?
        .1
        .to_ascii_lowercase();
    extensions
        .iter()
        .any(|e| e.eq_ignore_ascii_case(&ext))
        .then(|| t.into())
}

/// Watches the clipboard (when the setting is on) and offers to download a copied file link.
fn watch_clipboard(app: AppHandle) {
    std::thread::spawn(move || {
        let mut last = app.clipboard().read_text().unwrap_or_default();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(1000));
            let st = app.state::<App>();
            let (on, exts) = {
                let c = st.cfg.lock().unwrap();
                (c.clipboard_watch, c.capture_extensions.clone())
            };
            if !on {
                last = app.clipboard().read_text().unwrap_or_default();
                continue;
            }
            let Ok(now) = app.clipboard().read_text() else {
                continue;
            };
            if now == last {
                continue;
            }
            last = now.clone();
            let Some(url) = download_link(&now, &exts) else {
                continue;
            };
            // A link copied out of the app itself ("Copy link") is already in the list.
            let engine = st.engine.clone();
            let known = tauri::async_runtime::block_on(async move {
                engine.list().await.iter().any(|v| v.url == url)
            });
            if known {
                continue;
            }
            if let Some(url) = download_link(&now, &exts) {
                let ua = st.cfg.lock().unwrap().user_agent.clone();
                UiHooks(app.clone()).open_add(RequestContext {
                    url,
                    user_agent: ua,
                    browser: "clipboard".into(),
                    ..Default::default()
                });
            }
        }
    });
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn quit(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        app.state::<App>().engine.shutdown().await;
        app.exit(0);
    });
}

/// Turns engine events into webview events; updates window title, taskbar progress and tray tooltip.
fn forward(app: AppHandle, mut rx: tokio::sync::broadcast::Receiver<Event>) {
    tauri::async_runtime::spawn(async move {
        let mut sizes: HashMap<DownloadId, u64> = HashMap::new();
        // The last state of each download, and when it started running, to notice the moment it
        // finishes (a state that is already "completed" when the app starts is not news).
        let mut states: HashMap<DownloadId, State> = HashMap::new();
        let mut started: HashMap<DownloadId, std::time::Instant> = HashMap::new();
        loop {
            let ev = match rx.recv().await {
                Ok(e) => e,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => return,
            };
            match ev {
                Event::Added(v) => {
                    states.insert(v.id, v.state);
                    sizes.insert(v.id, v.size.unwrap_or(0));
                    let _ = app.emit("buddy://added", v);
                }
                Event::State(v) => {
                    sizes.insert(v.id, v.size.unwrap_or(0));
                    if v.state == State::Downloading {
                        started.entry(v.id).or_insert_with(std::time::Instant::now);
                    }
                    let before = states.insert(v.id, v.state);
                    if let Some(before) = before {
                        let secs = started
                            .get(&v.id)
                            .map(|t| t.elapsed().as_secs())
                            .unwrap_or(0);
                        if before != State::Completed && v.state == State::Completed {
                            note_finished(&app, &v, true, secs);
                            started.remove(&v.id);
                        } else if before != State::Failed && v.state == State::Failed {
                            note_finished(&app, &v, false, secs);
                            started.remove(&v.id);
                        }
                    }
                    if v.state != State::Downloading {
                        update_window(&app, &[], &sizes);
                    }
                    let _ = app.emit("buddy://state", v);
                }
                Event::Verify { id, progress } => {
                    let _ = app.emit("buddy://verify", json!({ "id": id, "progress": progress }));
                }
                Event::Network { online } => {
                    let _ = app.emit("buddy://network", json!({ "online": online }));
                }
                Event::Notice { id, message } => {
                    let _ = app.emit("buddy://notice", json!({ "id": id, "message": message }));
                }
                Event::Progress(items) => {
                    update_window(&app, &items, &sizes);
                    let _ = app.emit("buddy://progress", items);
                }
                Event::QueueFinished { action } => finish_later(&app, action),
                Event::Removed { id } => {
                    sizes.remove(&id);
                    states.remove(&id);
                    started.remove(&id);
                    let _ = app.emit("buddy://removed", json!({ "id": id }));
                }
            }
        }
    });
}

/// Gives the user 60 seconds to stop a schedule's "quit / sleep / shut down when done".
fn finish_later(app: &AppHandle, action: schedule::FinishAction) {
    use std::sync::atomic::Ordering::SeqCst;
    let round = app.state::<App>().finish_round.fetch_add(1, SeqCst) + 1;
    show_main(app);
    let _ = app.emit(
        "buddy://queue-finished",
        json!({ "action": action, "seconds": 60 }),
    );
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        if app.state::<App>().finish_round.load(SeqCst) != round {
            return;
        }
        match action {
            schedule::FinishAction::Quit => quit(&app),
            a => system::power(a),
        }
    });
}

/// A magnet link or .torrent file handed to the app by the system.
fn open_torrent(app: &AppHandle, source: String) {
    *app.state::<App>().opened.lock().unwrap() = Some(source);
    show_main(app);
    let _ = app.emit("buddy://open-torrent", ());
}

fn update_window(app: &AppHandle, items: &[ProgressItem], sizes: &HashMap<DownloadId, u64>) {
    // Finished torrents that are still uploading aren't progress.
    let items: Vec<_> = items.iter().filter(|p| p.seeding.is_none()).collect();
    let (done, total, speed) = items.iter().fold((0u64, 0u64, 0u64), |a, p| {
        (
            a.0 + p.downloaded,
            a.1 + sizes.get(&p.id).copied().unwrap_or(0),
            a.2 + p.speed,
        )
    });
    let Some(w) = app.get_webview_window("main") else {
        return;
    };
    if items.is_empty() || total == 0 {
        let _ = w.set_title("Download Buddy");
        let _ = w.set_progress_bar(ProgressBarState {
            status: Some(ProgressBarStatus::None),
            progress: None,
        });
    } else {
        let pct = (done * 100 / total).min(99);
        let _ = w.set_title(&format!("Download Buddy  {pct}%"));
        let _ = w.set_progress_bar(ProgressBarState {
            status: Some(ProgressBarStatus::Normal),
            progress: Some(pct),
        });
    }
    if let Some(t) = app.tray_by_id("tray") {
        let _ = t.set_tooltip(Some(if speed > 0 {
            format!("Download Buddy - {:.1} MB/s", speed as f64 / 1_048_576.0)
        } else {
            "Download Buddy".into()
        }));
    }
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "show", "Show Download Buddy", true, None::<&str>)?,
            &MenuItem::with_id(app, "pause_all", "Pause all", true, None::<&str>)?,
            &MenuItem::with_id(app, "resume_all", "Resume all", true, None::<&str>)?,
            &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
        ],
    )?;
    TrayIconBuilder::with_id("tray")
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("Download Buddy")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id.as_ref() {
            "show" => show_main(app),
            "quit" => quit(app),
            id @ ("pause_all" | "resume_all") => {
                let (app, pause) = (app.clone(), id == "pause_all");
                tauri::async_runtime::spawn(async move {
                    let e = &app.state::<App>().engine;
                    let list = e.list().await;
                    let pick = |s: &[State]| {
                        list.iter()
                            .filter(|v| s.contains(&v.state))
                            .map(|v| v.id)
                            .collect::<Vec<_>>()
                    };
                    let _ = if pause {
                        e.pause(pick(&[
                            State::Queued,
                            State::Probing,
                            State::Downloading,
                            State::Waiting,
                        ]))
                    } else {
                        e.resume(pick(&[State::Paused, State::Waiting]))
                    };
                });
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if let Some(s) = system::torrent_arg(&args) {
                open_torrent(app, s);
            } else if !args.iter().any(|a| a == "--background") {
                show_main(app)
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .setup(|app| {
            let data_dir = std::env::var_os("BUDDY_DATA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    dirs::data_dir()
                        .unwrap_or_else(|| PathBuf::from("."))
                        .join("DownloadBuddy")
                });
            std::fs::create_dir_all(&data_dir)?;
            system::sweep_replaced_programs();
            let mut cfg = Config::load(&data_dir.join("settings.json"));
            cfg.data_dir = Some(data_dir.clone());
            // Runs in the tray from sign-in on, like IDM (on by default; Settings turns it off).
            #[cfg(not(debug_assertions))]
            system::set_autostart(app.handle(), cfg.start_with_system);
            let (engine, rx) = tauri::async_runtime::block_on(async { Engine::start(cfg.clone()) });
            let cfg = Arc::new(Mutex::new(cfg));
            let ctx = Ctx::new(
                engine.clone(),
                cfg.clone(),
                Arc::new(UiHooks(app.handle().clone())),
            );
            app.manage(App {
                engine,
                cfg,
                data_dir: data_dir.clone(),
                ipc: Mutex::new(None),
                ctx: ctx.clone(),
                opened: Mutex::new(system::torrent_arg(&std::env::args().collect::<Vec<_>>())),
                link_headers: Default::default(),
                finish_round: Default::default(),
                finished: Default::default(),
                finished_pending: Default::default(),
            });
            app.manage(update::Found::default());
            forward(app.handle().clone(), rx);
            setup_tray(app.handle())?;
            watch_clipboard(app.handle().clone());
            // Browser integration: tell browsers where buddy-host is, then listen for it.
            registrar::register_hosts(&data_dir, &registrar::host_exe());
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                match buddy_core::ipc::server::serve(&data_dir, ctx).await {
                    Ok(h) => *handle.state::<App>().ipc.lock().unwrap() = Some(h),
                    Err(e) => eprintln!("browser integration unavailable: {e}"),
                }
            });
            // yt-dlp changes often: a copy we installed is refreshed once a week.
            if app.state::<App>().cfg.lock().unwrap().ytdlp_auto_update {
                let engine = app.state::<App>().engine.clone();
                tauri::async_runtime::spawn(async move {
                    engine.update_tools_if_due().await;
                });
            }
            // macOS delivers magnet links as events rather than arguments.
            #[cfg(target_os = "macos")]
            {
                use tauri_plugin_deep_link::DeepLinkExt;
                let handle = app.handle().clone();
                app.deep_link().on_open_url(move |e| {
                    if let Some(u) = e.urls().first() {
                        open_torrent(&handle, u.to_string());
                    }
                });
            }
            // Started by the browser extension: stay in the tray until the user opens the window.
            // After an update the installer starts the app with the old arguments: whoever pressed
            // "Update" wants to see the window again.
            let updated = update::take_restart_marker(&app.state::<App>().data_dir);
            if updated || !std::env::args().any(|a| a == "--background") {
                show_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|w, ev| {
            // The small "finished" window just closes.
            if w.label() == "finished" {
                if let WindowEvent::Destroyed = ev {
                    w.app_handle()
                        .state::<App>()
                        .finished
                        .lock()
                        .unwrap()
                        .clear();
                }
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = ev {
                api.prevent_close();
                let app = w.app_handle();
                let st = app.state::<App>();
                if st.cfg.lock().unwrap().close_to_tray {
                    let _ = w.hide();
                    let marker = st.data_dir.join(".tray-hint-shown");
                    if !marker.exists() {
                        let _ = std::fs::write(marker, "");
                        let _ = app.emit("buddy://tray-hint", ());
                    }
                } else {
                    quit(app);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            check_browsers,
            repair_integration,
            probe_url,
            add_download,
            pause,
            resume,
            start_now,
            reorder,
            set_speed_limit,
            get_details,
            refresh_link,
            remove,
            list_downloads,
            open_file,
            show_in_folder,
            get_settings,
            set_settings,
            link_class,
            media_preview,
            media_warm,
            free_space,
            media_resolve,
            media_add,
            media_add_playlist,
            stream_add,
            stop_recording,
            tools_status,
            tools_install,
            torrent_info,
            torrent_add,
            take_opened,
            cancel_finish,
            stop_seeding,
            finished_items,
            close_finished,
            update::check_update,
            update::install_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running Download Buddy");
}
