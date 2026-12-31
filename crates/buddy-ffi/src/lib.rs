//! buddy-core for the Android app. Values cross as JSON in the same shape as on desktop.
//! Calls that wait (network, database) block: Kotlin makes them on Dispatchers.IO.
#[cfg(target_os = "android")]
mod android;
mod callbacks;

pub use callbacks::{BridgeHooks, EventListener, LineSink, MediaExit, MediaGateway};

use buddy_core::ipc::handlers::Ctx;
use buddy_core::media::{resolver, ytdlp::MediaSpec, MediaBackend};
use buddy_core::{bridge, http, schedule, stream::StreamSpec, torrent};
use buddy_core::{AddRequest, BuddyError, Config, DownloadId, Engine, EngineHandle, Event};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use std::{
    future::Future,
    panic::{catch_unwind, AssertUnwindSafe},
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::{
    runtime::{Handle, Runtime},
    sync::broadcast::{error::RecvError, Receiver},
};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("{code}: {detail}")]
    Failed { code: String, detail: String },
}

fn fail(code: &str, detail: impl ToString) -> FfiError {
    FfiError::Failed {
        code: code.into(),
        detail: detail.to_string(),
    }
}

impl From<BuddyError> for FfiError {
    fn from(e: BuddyError) -> Self {
        fail(&e.code(), e.message())
    }
}

/// An exception thrown by Kotlin in a callback that returns an error.
impl From<uniffi::UnexpectedUniFFICallbackError> for FfiError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        fail("E_OTHER", e.reason)
    }
}

type R<T> = Result<T, FfiError>;

fn json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).expect("plain data")
}

fn parse<T: DeserializeOwned>(s: &str) -> R<T> {
    serde_json::from_str(s).map_err(|e| fail("E_BAD_REQUEST", e))
}

/// `[["Cookie","a=b"], ...]`, or an empty string for none.
fn headers(s: &str) -> R<Vec<(String, String)>> {
    if s.is_empty() {
        Ok(vec![])
    } else {
        parse(s)
    }
}

fn one(id: &str) -> R<DownloadId> {
    id.parse().map_err(|_| fail("E_BAD_REQUEST", "Bad id."))
}

fn many(ids: &[String]) -> R<Vec<DownloadId>> {
    ids.iter().map(|i| one(i)).collect()
}

/// `text` (a JSON object) laid over `base`, so fields it leaves out keep their value.
fn overlay(base: &Config, text: &str) -> Option<Config> {
    let Value::Object(new) = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()? else {
        return None;
    };
    let mut v = serde_json::to_value(base).ok()?;
    v.as_object_mut()?.extend(new);
    Some(Config {
        data_dir: base.data_dir.clone(),
        ffmpeg_path: base.ffmpeg_path.clone(),
        ffmpeg_env: base.ffmpeg_env.clone(),
        hold: base.hold.clone(),
        ..serde_json::from_value(v).ok()?
    })
}

#[derive(uniffi::Record)]
pub struct EngineInit {
    /// Database and settings.json.
    pub data_dir: String,
    /// Where downloads go until the settings say otherwise.
    pub download_dir: String,
    /// Not used by the engine (Android already points TMPDIR at it).
    pub cache_dir: String,
    pub ffmpeg_path: Option<String>,
    /// LD_LIBRARY_PATH for that FFmpeg.
    pub ffmpeg_lib_path: Option<String>,
    /// A hold in force from the start, as for `set_hold`.
    #[uniffi(default = None)]
    pub hold: Option<String>,
}

#[derive(uniffi::Object)]
pub struct BuddyEngine {
    engine: EngineHandle,
    cfg: Arc<Mutex<Config>>,
    settings_file: PathBuf,
    bridge: Mutex<Option<bridge::Bridge>>,
    handle: Handle,
    /// Only taken when dropped.
    runtime: Option<Runtime>,
}

impl Drop for BuddyEngine {
    fn drop(&mut self) {
        // Don't wait for a yt-dlp run that is still going.
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_background();
        }
    }
}

fn emit(listener: &dyn EventListener, e: &Event) {
    // An exception in the listener must not end the events.
    let _ = catch_unwind(AssertUnwindSafe(|| listener.on_event(json(e))));
}

fn forward(
    listener: Box<dyn EventListener>,
    mut rx: Receiver<Event>,
    engine: EngineHandle,
    handle: Handle,
) {
    std::thread::spawn(move || loop {
        match rx.blocking_recv() {
            Ok(e) => emit(&*listener, &e),
            // Fell behind: send everything's current state instead.
            Err(RecvError::Lagged(_)) => {
                for v in handle.block_on(engine.list()) {
                    emit(&*listener, &Event::State(v));
                }
            }
            Err(RecvError::Closed) => break,
        }
    });
}

impl BuddyEngine {
    /// Waits for `f`, also when called from inside one of our own callbacks.
    fn wait<F: Future>(&self, f: F) -> F::Output {
        if Handle::try_current().is_ok() {
            tokio::task::block_in_place(|| self.handle.block_on(f))
        } else {
            self.handle.block_on(f)
        }
    }

    fn add_now(&self, req: AddRequest) -> R<String> {
        Ok(self.wait(self.engine.add(req))?.to_string())
    }

    fn torrent_info(&self, magnet: Option<String>, bytes: Option<Vec<u8>>) -> R<String> {
        let source = torrent::Source {
            magnet,
            bytes,
            peers: vec![],
        };
        Ok(json(&self.wait(self.engine.torrent_info(source))?))
    }

    fn save(&self, c: &Config) -> R<()> {
        c.save(&self.settings_file)
            .map_err(|e| fail("E_SETTINGS", format!("Couldn't save settings: {e}")))
    }

    /// `start_bridge` on a port of the caller's choosing (0 = any), for tests.
    pub fn start_bridge_on(&self, port: u16, hooks: Box<dyn BridgeHooks>) -> R<u16> {
        let ctx = Ctx::new(
            self.engine.clone(),
            self.cfg.clone(),
            Arc::new(callbacks::Bridged(hooks)),
        );
        let mut slot = self.bridge.lock().unwrap();
        if let Some(old) = slot.take() {
            self.wait(old.stop());
        }
        let server = self
            .wait(bridge::serve(port, ctx))
            .map_err(|e| fail("E_BRIDGE", format!("Couldn't listen for the browser: {e}")))?;
        let port = server.port;
        *slot = Some(server);
        Ok(port)
    }
}

#[uniffi::export]
impl BuddyEngine {
    #[uniffi::constructor]
    pub fn new(
        init: EngineInit,
        listener: Box<dyn EventListener>,
        media: Option<Box<dyn MediaGateway>>,
    ) -> R<Arc<Self>> {
        let data_dir = PathBuf::from(&init.data_dir);
        std::fs::create_dir_all(&data_dir).map_err(BuddyError::from)?;
        let settings_file = data_dir.join("settings.json");
        let defaults = Config {
            download_dir: init.download_dir.into(),
            max_active: 2,
            auto_resume: true,
            data_dir: Some(data_dir),
            ffmpeg_path: init.ffmpeg_path.map(PathBuf::from),
            ffmpeg_env: init
                .ffmpeg_lib_path
                .map(|p| ("LD_LIBRARY_PATH".into(), p))
                .into_iter()
                .collect(),
            hold: init.hold,
            ..Default::default()
        };
        let cfg = std::fs::read_to_string(&settings_file)
            .ok()
            .and_then(|s| overlay(&defaults, &s))
            .unwrap_or(defaults);
        let _ = std::fs::create_dir_all(&cfg.download_dir);

        let runtime = Runtime::new().map_err(BuddyError::from)?;
        let handle = runtime.handle().clone();
        let backend = media.map(|m| Arc::new(callbacks::Gateway(m)) as Arc<dyn MediaBackend>);
        let (engine, events) = {
            let _inside = handle.enter();
            Engine::start_with(cfg.clone(), backend)
        };
        forward(listener, events, engine.clone(), handle.clone());
        Ok(Arc::new(Self {
            engine,
            cfg: Arc::new(Mutex::new(cfg)),
            settings_file,
            bridge: Default::default(),
            handle,
            runtime: Some(runtime),
        }))
    }

    // ---------- add and inspect ----------

    /// An AddRequest; send `"start": true` or it is added paused.
    pub fn add(&self, request_json: String) -> R<String> {
        self.add_now(parse(&request_json)?)
    }

    /// ProbeInfo: size, name and whether it can resume.
    pub fn probe(&self, url: String, headers_json: String) -> R<String> {
        let h = headers(&headers_json)?;
        let dir = self.cfg.lock().unwrap().download_dir.clone();
        Ok(json(&self.wait(self.engine.probe(&url, &h, &dir))?))
    }

    /// Resolution: a file, a stream, a video, a playlist...
    pub fn resolve(&self, url: String, headers_json: String, playlist: bool) -> R<String> {
        let h = headers(&headers_json)?;
        Ok(json(&self.wait(self.engine.resolve(&url, &h, playlist))?))
    }

    /// Preview ({"title","uploader","thumbnail"}), to show while `resolve` works. All null when
    /// the page can't be read.
    pub fn preview(&self, url: String, headers_json: String) -> String {
        let h = headers(&headers_json).unwrap_or_default();
        json(&self.wait(self.engine.preview(&url, &h)).unwrap_or_default())
    }

    pub fn add_media(
        &self,
        url: String,
        media_spec_json: String,
        headers_json: String,
        dir: Option<String>,
        source: Option<String>,
    ) -> R<String> {
        let spec: MediaSpec = parse(&media_spec_json)?;
        self.add_now(resolver::media_request(
            &url,
            spec,
            dir.map(PathBuf::from),
            headers(&headers_json)?,
            source,
        ))
    }

    /// An HLS or DASH link.
    pub fn add_stream(
        &self,
        url: String,
        stream_spec_json: String,
        headers_json: String,
        dir: Option<String>,
        source: Option<String>,
    ) -> R<String> {
        http::check_url(&url)?;
        let spec: StreamSpec = parse(&stream_spec_json)?;
        self.add_now(resolver::stream_request(
            &url,
            spec,
            dir.map(PathBuf::from),
            headers(&headers_json)?,
            source,
        ))
    }

    /// TorrentInfo (the list of files) of a magnet link.
    pub fn torrent_info_magnet(&self, magnet: String) -> R<String> {
        self.torrent_info(Some(magnet.trim().into()), None)
    }

    /// TorrentInfo of a .torrent file's contents.
    pub fn torrent_info_file(&self, bytes: Vec<u8>) -> R<String> {
        self.torrent_info(None, Some(bytes))
    }

    /// `info_json` is what torrent_info_* returned; `files` are indexes into it (None = all).
    pub fn add_torrent(
        &self,
        info_json: String,
        files: Option<Vec<u32>>,
        dir: Option<String>,
    ) -> R<String> {
        let info: torrent::TorrentInfo = parse(&info_json)?;
        let files = files.map(|f| f.into_iter().map(|i| i as usize).collect());
        let dir = dir.map(PathBuf::from);
        self.add_now(torrent::request(&info, files, vec![], dir, None))
    }

    // ---------- control ----------

    pub fn pause(&self, ids: Vec<String>) -> R<()> {
        Ok(self.engine.pause(many(&ids)?)?)
    }

    pub fn resume(&self, ids: Vec<String>) -> R<()> {
        Ok(self.engine.resume(many(&ids)?)?)
    }

    pub fn start_now(&self, ids: Vec<String>) -> R<()> {
        Ok(self.engine.start_now(many(&ids)?)?)
    }

    pub fn remove(&self, ids: Vec<String>, delete_file: bool) -> R<()> {
        Ok(self.engine.remove(many(&ids)?, delete_file)?)
    }

    /// Moves `ids` in front of `before` (None = to the end of the queue).
    pub fn reorder(&self, ids: Vec<String>, before: Option<String>) -> R<()> {
        let before = before.as_deref().map(one).transpose()?;
        Ok(self.engine.reorder(many(&ids)?, before)?)
    }

    pub fn stop_recording(&self, id: String) -> R<()> {
        Ok(self.engine.stop_recording(one(&id)?)?)
    }

    pub fn stop_seeding(&self, ids: Vec<String>) -> R<()> {
        Ok(self.engine.stop_seeding(many(&ids)?)?)
    }

    /// Bytes per second, None = unlimited. `id` None is the global limit (saved in settings).
    pub fn set_speed_limit(&self, id: Option<String>, rate: Option<u64>) -> R<()> {
        let id = id.as_deref().map(one).transpose()?;
        self.engine.set_speed_limit(id, rate)?;
        if id.is_none() {
            let mut cfg = self.cfg.lock().unwrap();
            cfg.speed_limit = rate;
            self.save(&cfg)?;
        }
        Ok(())
    }

    /// RefreshOutcome: {"result":"accepted"} or {"result":"mismatch","reason":...}.
    pub fn refresh_link(
        &self,
        id: String,
        url: String,
        headers_json: String,
        force: bool,
    ) -> R<String> {
        let h = headers(&headers_json)?;
        let outcome = self.wait(self.engine.refresh_link(one(&id)?, &url, h, force))?;
        Ok(json(&outcome))
    }

    // ---------- state ----------

    /// Every download (DownloadView), oldest first; sort by queuePos for the queue.
    pub fn list(&self) -> String {
        json(&self.wait(self.engine.list()))
    }

    /// DownloadDetails.
    pub fn details(&self, id: String) -> Option<String> {
        self.wait(self.engine.details(one(&id).ok()?))
            .map(|d| json(&d))
    }

    /// Config.
    pub fn settings(&self) -> String {
        json(&*self.cfg.lock().unwrap())
    }

    /// Checks, saves and applies; returns the result. Fields left out are unchanged.
    pub fn set_settings(&self, json_text: String) -> R<String> {
        let mut cfg = self.cfg.lock().unwrap();
        let mut c = overlay(&cfg, &json_text)
            .ok_or_else(|| fail("E_SETTINGS", "Those settings can't be read."))?;
        c.validate().map_err(|m| fail("E_SETTINGS", m))?;
        self.save(&c)?;
        self.engine.set_config(c.clone())?;
        *cfg = c;
        Ok(json(&*cfg))
    }

    /// Records where a finished file was published (a content URI).
    pub fn set_location(&self, id: String, uri: Option<String>) -> R<()> {
        Ok(self.engine.set_location(one(&id)?, uri)?)
    }

    // ---------- environment ----------

    pub fn network_changed(&self, online: bool) -> R<()> {
        Ok(self.engine.network_changed(online)?)
    }

    /// "wifi" or "charging" stops everything until called with None. Not saved.
    pub fn set_hold(&self, reason: Option<String>) -> R<()> {
        Ok(self.engine.set_hold(reason)?)
    }

    /// A schedule's alarm: `on_finish` is "nothing", "quit", "sleep" or "shutdown".
    pub fn run_schedule(&self, start: bool, on_finish: String) -> R<()> {
        let finish = parse(&json(&on_finish))?;
        let action = if start {
            schedule::Action::Start(finish)
        } else {
            schedule::Action::Stop
        };
        Ok(self.engine.run_schedule(action)?)
    }

    // ---------- the browser on this phone ----------

    /// Listens on 127.0.0.1 and returns the port. Calling again replaces the hooks.
    pub fn start_bridge(&self, hooks: Box<dyn BridgeHooks>) -> R<u16> {
        self.start_bridge_on(bridge::PORT, hooks)
    }

    pub fn stop_bridge(&self) {
        let old = self.bridge.lock().unwrap().take();
        if let Some(b) = old {
            self.wait(b.stop());
        }
    }

    /// {"code","expiresAt"}: a code to type into the extension (expiresAt in unix seconds).
    pub fn start_pairing(&self) -> String {
        json(&self.engine.start_pairing())
    }

    /// [{"label","createdAt","lastUsed"}]
    pub fn paired_browsers(&self) -> String {
        json(&self.engine.paired_browsers())
    }

    pub fn revoke_pairings(&self) {
        self.engine.revoke_pairings()
    }

    /// Stops the bridge and the downloads and saves. The engine can't be used afterwards.
    pub fn shutdown(&self) {
        self.stop_bridge();
        self.wait(self.engine.shutdown());
    }
}

/// "video", "videoSite" or "other", from the address alone: whether to open the video sheet at
/// once.
#[uniffi::export]
pub fn link_class(url: String) -> String {
    buddy_core::media::sites::classify(&url).as_str().into()
}

/// "md5", "sha1", "sha256" or "sha512" when `text` is a checksum, else None.
#[uniffi::export]
pub fn check_checksum(text: String) -> Option<String> {
    let c = buddy_core::verify::parse_user_checksum(&text)?;
    serde_json::to_value(c.algo).ok()?.as_str().map(Into::into)
}

/// The first web or magnet link in shared or copied text.
#[uniffi::export]
pub fn first_url(text: String) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || "<>\"".contains(c))
        .find_map(|word| {
            let lower = word.to_ascii_lowercase();
            let start = ["https://", "http://", "magnet:?"]
                .iter()
                .filter_map(|p| lower.find(p))
                .min()?;
            let mut url = &word[start..];
            // Punctuation that ends the sentence, not the link.
            while let Some(c) = url.chars().last() {
                let extra = ".,;:!?'".contains(c)
                    || (c == ')' && url.matches('(').count() < url.matches(')').count())
                    || (c == ']' && url.matches('[').count() < url.matches(']').count());
                if !extra {
                    break;
                }
                url = &url[..url.len() - c.len_utf8()];
            }
            let ok = if url.to_ascii_lowercase().starts_with("magnet:") {
                url.len() > "magnet:?".len()
            } else {
                http::check_url(url).is_ok()
            };
            ok.then(|| url.to_string())
        })
}
