//! buddy-core: the download engine. All download logic lives here; the desktop app,
//! the CLI and (later) Android are thin shells around it.
pub mod awake;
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
pub mod store;
pub mod stream;
pub mod torrent;
pub mod types;
pub mod verify;

pub use config::Config;
pub use error::{BuddyError, ErrorInfo};
pub use manager::Command;
pub use types::*;

use reqwest::header::HeaderMap;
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
    client: reqwest::Client,
    ua: String,
    data_dir: Option<std::path::PathBuf>,
    torrents: std::sync::Arc<torrent::Torrents>,
    dht: bool,
}

impl Engine {
    /// Spawns the manager on the current tokio runtime. With a `data_dir` downloads are saved in
    /// `buddy.db` there; without one everything lives in memory (tests, one-shot CLI use).
    pub fn start(cfg: Config) -> (EngineHandle, broadcast::Receiver<Event>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let (evt, evt_rx) = broadcast::channel(4096);
        let store = match &cfg.data_dir {
            Some(d) => {
                let _ = std::fs::create_dir_all(d);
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
            client: http::probe_client(&cfg.user_agent),
            ua: cfg.user_agent.clone(),
            data_dir: cfg.data_dir.clone(),
            torrents: Default::default(),
            dht: cfg.torrent_dht,
        };
        let torrents = std::sync::Arc::new(torrent::Torrents::default());
        let handle = EngineHandle {
            torrents: torrents.clone(),
            ..handle
        };
        tokio::spawn(manager::Manager::run(cfg, store, evt, rx, torrents));
        (handle, evt_rx)
    }
}

fn gone<T>(_: T) -> BuddyError {
    BuddyError::Other("The download engine stopped.".into())
}

impl EngineHandle {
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
        let mut p = tokio::time::timeout(
            std::time::Duration::from_secs(secs),
            http::probe(&self.client, url, &h),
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
        tokio::time::timeout(
            std::time::Duration::from_secs(15),
            http::probe(&self.client, url, &h),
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
        if self.send(Command::Shutdown(r)).is_ok() {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(8), rx).await;
        }
    }

    /// Ends a live recording and keeps the file.
    pub fn stop_recording(&self, id: DownloadId) -> error::Result<()> {
        self.send(Command::StopRecording(id))
    }

    /// What a link is: a file, a stream, a video page, a playlist...
    pub async fn resolve(
        &self,
        url: &str,
        headers: &[(String, String)],
        playlist: bool,
    ) -> error::Result<media::resolver::Resolution> {
        media::resolver::resolve(
            &self.client,
            self.data_dir.as_deref(),
            url,
            headers,
            playlist,
        )
        .await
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
        media::tools::install(tool, d, progress).await
    }

    /// Replaces a managed yt-dlp that's more than a week old. Returns whether it did.
    pub async fn update_tools_if_due(&self) -> bool {
        let Some(d) = self.data_dir.as_deref() else {
            return false;
        };
        let t = media::tools::Tool::YtDlp;
        media::tools::update_due(d, t) && media::tools::install(t, d, &|_, _| {}).await.is_ok()
    }

    pub fn data_dir(&self) -> Option<&std::path::Path> {
        self.data_dir.as_deref()
    }

    pub fn user_agent(&self) -> &str {
        &self.ua
    }
}
