//! buddy-core: the download engine. All download logic lives here; the desktop app,
//! the CLI and (later) Android are thin shells around it.
pub mod awake;
#[cfg(feature = "bridge")]
pub mod bridge;
pub mod capture;
pub mod category;
pub mod config;
pub mod diskspace;
pub mod error;
pub mod http;
pub mod ipc;
pub mod limiter;
pub mod manager;
pub mod media;
pub mod persist;
pub mod progress;
pub mod registrar;
pub mod retry;
pub mod schedule;
pub mod secrets;
pub mod store;
pub mod stream;
pub mod torrent;
pub mod types;
pub mod verify;

pub use config::Config;
pub use error::{BuddyError, ErrorInfo};
pub use manager::Command;
pub use types::*;

use media::MediaBackend;
use reqwest::header::HeaderMap;
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc, oneshot};

/// "1.5 MB" style size text (decimal units, like the UI).
pub fn fmt_size(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1000.0 && i < U.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

pub struct Engine;

#[derive(Clone)]
pub struct EngineHandle {
    tx: mpsc::UnboundedSender<Command>,
    client: Arc<std::sync::RwLock<reqwest::Client>>,
    ua: String,
    data_dir: Option<std::path::PathBuf>,
    torrents: Arc<torrent::Torrents>,
    dht: bool,
    backend: Option<Arc<dyn MediaBackend>>,
    /// What previews are fetched with (no redirects to another site).
    pages: Arc<std::sync::RwLock<reqwest::Client>>,
    /// Lookups answered lately.
    recent: Arc<media::resolver::Recent>,
    /// The yt-dlp started ahead of the next lookup (desktop).
    warm: media::warm::Warm,
    #[cfg(feature = "bridge")]
    store: store::Store,
    #[cfg(feature = "bridge")]
    pairing: Arc<bridge::pair::Pairing>,
}

impl Engine {
    /// Spawns the manager on the current tokio runtime. With a `data_dir` downloads are saved in
    /// `buddy.db` there; without one everything lives in memory (tests, one-shot CLI use).
    pub fn start(cfg: Config) -> (EngineHandle, broadcast::Receiver<Event>) {
        Self::start_with(cfg, None)
    }

    /// Same, with yt-dlp run by `backend` instead of started as a program.
    pub fn start_with(
        cfg: Config,
        backend: Option<Arc<dyn MediaBackend>>,
    ) -> (EngineHandle, broadcast::Receiver<Event>) {
        http::set_proxy(&cfg.proxy_mode, &cfg.proxy_url);
        let (tx, rx) = mpsc::unbounded_channel();
        let (evt, evt_rx) = broadcast::channel(4096);
        let store = match &cfg.data_dir {
            Some(d) => {
                let _ = std::fs::create_dir_all(d);
                // Cookies, sign-ins and settings live here: nobody else on this computer reads them.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700));
                }
                store::Store::open(Some(&d.join("buddy.db"))).unwrap_or_else(|e| {
                    tracing::error!("can't open the database ({e}); downloads won't be saved");
                    store::Store::open(None).expect("in-memory database")
                })
            }
            None => store::Store::open(None).expect("in-memory database"),
        };
        if let Some(d) = &cfg.data_dir {
            store::import_v01_json(&store, &d.join("downloads.json"));
        }
        let handle = EngineHandle {
            tx,
            client: Arc::new(std::sync::RwLock::new(http::probe_client(&cfg.user_agent))),
            ua: cfg.user_agent.clone(),
            data_dir: cfg.data_dir.clone(),
            torrents: Default::default(),
            dht: cfg.torrent_dht,
            backend: backend.clone(),
            pages: Arc::new(std::sync::RwLock::new(media::preview::client(
                &cfg.user_agent,
            ))),
            recent: Default::default(),
            warm: Default::default(),
            #[cfg(feature = "bridge")]
            store: store.clone(),
            #[cfg(feature = "bridge")]
            pairing: Default::default(),
        };
        let torrents = handle.torrents.clone();
        tokio::spawn(manager::Manager::run(
            cfg, store, evt, rx, torrents, backend,
        ));
        (handle, evt_rx)
    }
}

fn gone<T>(_: T) -> BuddyError {
    BuddyError::Other("The download engine stopped.".into())
}

impl EngineHandle {
    fn client(&self) -> reqwest::Client {
        self.client.read().unwrap().clone()
    }

    pub fn send(&self, cmd: Command) -> error::Result<()> {
        self.tx.send(cmd).map_err(gone)
    }

    pub async fn add(&self, req: AddRequest) -> error::Result<DownloadId> {
        let (reply, rx) = oneshot::channel();
        self.send(Command::Add { req, reply })?;
        rx.await.map_err(gone)?
    }

    pub fn pause(&self, ids: Vec<DownloadId>) -> error::Result<()> {
        self.send(Command::Pause(ids))
    }

    pub fn resume(&self, ids: Vec<DownloadId>) -> error::Result<()> {
        self.send(Command::Resume(ids))
    }

    /// Starts now, even when the queue is full.
    pub fn start_now(&self, ids: Vec<DownloadId>) -> error::Result<()> {
        self.send(Command::StartNow(ids))
    }

    pub fn remove(&self, ids: Vec<DownloadId>, delete_file: bool) -> error::Result<()> {
        self.send(Command::Remove { ids, delete_file })
    }

    /// Moves `ids` in front of `before` (or to the end of the queue).
    pub fn reorder(&self, ids: Vec<DownloadId>, before: Option<DownloadId>) -> error::Result<()> {
        self.send(Command::Reorder { ids, before })
    }

    /// `id: None` is the global limit. `rate` is bytes per second; `None` = unlimited.
    pub fn set_speed_limit(&self, id: Option<DownloadId>, rate: Option<u64>) -> error::Result<()> {
        self.send(Command::SetSpeedLimit { id, rate })
    }

    pub fn set_config(&self, cfg: Config) -> error::Result<()> {
        http::set_proxy(&cfg.proxy_mode, &cfg.proxy_url);
        *self.client.write().unwrap() = http::probe_client(&cfg.user_agent);
        *self.pages.write().unwrap() = media::preview::client(&cfg.user_agent);
        self.send(Command::SetConfig(cfg))
    }

    pub async fn list(&self) -> Vec<DownloadView> {
        let (r, rx) = oneshot::channel();
        if self.send(Command::List(r)).is_err() {
            return vec![];
        }
        rx.await.unwrap_or_default()
    }

    pub async fn details(&self, id: DownloadId) -> Option<DownloadDetails> {
        let (r, rx) = oneshot::channel();
        self.send(Command::Details(id, r)).ok()?;
        rx.await.ok().flatten()
    }

    /// Same, with a shorter budget (the browser is waiting for the answer).
    pub async fn probe_within(
        &self,
        url: &str,
        headers: &[(String, String)],
        dir: &std::path::Path,
        secs: u64,
    ) -> error::Result<ProbeInfo> {
        let h: HeaderMap = http::header_map(headers);
        let client = self.client();
        let mut p = tokio::time::timeout(
            std::time::Duration::from_secs(secs),
            http::probe(&client, url, &h),
        )
        .await
        .map_err(|_| BuddyError::Timeout)??;
        let unique = http::naming::unique_path(dir, &p.suggested_name);
        p.base_name = p.suggested_name.clone();
        p.suggested_name = unique.file_name().unwrap().to_string_lossy().into_owned();
        Ok(p)
    }

    /// Asks the server about a link (15 s budget). The suggested name is unique inside `dir`.
    pub async fn probe(
        &self,
        url: &str,
        headers: &[(String, String)],
        dir: &std::path::Path,
    ) -> error::Result<ProbeInfo> {
        let mut p = self.probe_raw(url, headers).await?;
        let unique = http::naming::unique_path(dir, &p.suggested_name);
        p.base_name = p.suggested_name.clone();
        p.suggested_name = unique.file_name().unwrap().to_string_lossy().into_owned();
        Ok(p)
    }

    async fn probe_raw(&self, url: &str, headers: &[(String, String)]) -> error::Result<ProbeInfo> {
        let h: HeaderMap = http::header_map(headers);
        let client = self.client();
        tokio::time::timeout(
            std::time::Duration::from_secs(15),
            http::probe(&client, url, &h),
        )
        .await
        .map_err(|_| BuddyError::Timeout)?
    }

    /// Gives a stalled download a fresh link. The new link is checked against what we already have;
    /// a different file is refused unless `force` (which restarts from zero).
    pub async fn refresh_link(
        &self,
        id: DownloadId,
        url: &str,
        headers: Vec<(String, String)>,
        force: bool,
    ) -> error::Result<RefreshOutcome> {
        let info = self.probe_raw(url, &headers).await?;
        let (reply, rx) = oneshot::channel();
        self.send(Command::RefreshLink {
            id,
            url: url.into(),
            headers,
            info,
            force,
            reply,
        })?;
        rx.await.map_err(gone)?
    }

    /// Pauses everything, waits for the tasks to stop and saves.
    pub async fn shutdown(&self) {
        let (r, rx) = oneshot::channel();
        let tasks = async {
            if self.send(Command::Shutdown(r)).is_ok() {
                let _ = tokio::time::timeout(std::time::Duration::from_secs(8), rx).await;
            }
        };
        tokio::join!(tasks, self.warm.close());
    }

    /// Ends a live recording and keeps the file.
    pub fn stop_recording(&self, id: DownloadId) -> error::Result<()> {
        self.send(Command::StopRecording(id))
    }

    /// Stops uploading finished torrents.
    pub fn stop_seeding(&self, ids: Vec<DownloadId>) -> error::Result<()> {
        self.send(Command::StopSeeding(ids))
    }

    /// While there is a reason ("wifi", "charging") nothing runs; `None` releases it.
    pub fn set_hold(&self, reason: Option<String>) -> error::Result<()> {
        self.send(Command::SetHold(reason))
    }

    /// Tells the engine the network came or went, so it needn't find out by polling.
    pub fn network_changed(&self, online: bool) -> error::Result<()> {
        self.send(Command::NetworkChanged(online))
    }

    /// Records where a finished file was published, after moving it away: removing the download
    /// then leaves its old path alone, and deleting the published copy is the caller's job.
    pub fn set_location(&self, id: DownloadId, uri: Option<String>) -> error::Result<()> {
        self.send(Command::SetLocation { id, uri })
    }

    /// What a link is: a file, a stream, a video page, a playlist... An answer is remembered
    /// for a few minutes.
    pub async fn resolve(
        &self,
        url: &str,
        headers: &[(String, String)],
        playlist: bool,
    ) -> error::Result<media::resolver::Resolution> {
        if let Some(known) = self.recent.get(url, headers, playlist) {
            return Ok(known);
        }
        let found = media::resolver::resolve(
            &self.client(),
            self.data_dir.as_deref(),
            self.backend.as_ref(),
            Some(&self.warm),
            url,
            headers,
            playlist,
        )
        .await?;
        self.recent.put(url, headers, playlist, &found);
        Ok(found)
    }

    /// A title and picture for a link, within a few seconds and without yt-dlp: something to
    /// show while `resolve` works.
    pub async fn preview(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> error::Result<media::preview::Preview> {
        let client = self.pages.read().unwrap().clone();
        media::preview::fetch(&client, url, headers).await
    }

    /// Starts a yt-dlp ahead of the next lookup, so that it has less to do (desktop: a media
    /// backend runs its own). Returns at once; needs a tokio runtime.
    pub fn warm_media(&self) {
        if self.backend.is_some() || tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        // Without FFmpeg no lookup is made at all (see `resolve`).
        if let Some(tools) = media::ytdlp::Tools::find(self.data_dir.as_deref(), None) {
            if tools.ffmpeg.is_some() {
                media::ytdlp::prepare(&tools, &self.warm);
            }
        }
    }

    /// Starts or stops the queue the way a schedule rule does.
    pub fn run_schedule(&self, action: schedule::Action) -> error::Result<()> {
        self.send(Command::Schedule(action))
    }

    /// Lists the files of a magnet link or .torrent file, for the file picker.
    pub async fn torrent_info(
        &self,
        source: torrent::Source,
    ) -> error::Result<torrent::TorrentInfo> {
        self.torrents
            .info(
                source,
                &torrent::session_dir(self.data_dir.as_deref()),
                self.dht,
            )
            .await
    }

    pub async fn tools_status(&self) -> Vec<media::tools::ToolStatus> {
        media::tools::status(self.data_dir.as_deref()).await
    }

    pub async fn install_tool(
        &self,
        tool: media::tools::Tool,
        progress: &(dyn Fn(u64, Option<u64>) + Sync),
    ) -> error::Result<std::path::PathBuf> {
        let d = self
            .data_dir
            .as_deref()
            .ok_or_else(|| BuddyError::Other("No place to keep the tools.".into()))?;
        // A waiting yt-dlp would keep Windows from letting go of the program.
        let _held = self.warm.hold().await;
        let installed = media::tools::install(tool, d, progress).await;
        self.recent.clear();
        installed
    }

    /// Replaces a managed yt-dlp that's more than a week old. Returns whether it did.
    pub async fn update_tools_if_due(&self) -> bool {
        let Some(d) = self.data_dir.as_deref() else {
            return false;
        };
        let t = media::tools::Tool::YtDlp;
        if !media::tools::update_due(d, t) {
            return false;
        }
        let _held = self.warm.hold().await;
        media::tools::install(t, d, &|_, _| {}).await.is_ok()
    }

    pub fn data_dir(&self) -> Option<&std::path::Path> {
        self.data_dir.as_deref()
    }

    pub fn user_agent(&self) -> &str {
        &self.ua
    }
}
