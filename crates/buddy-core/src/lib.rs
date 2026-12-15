//! buddy-core: the download engine. All download logic lives here; the desktop app,
//! the CLI and (later) Android are thin shells around it.
pub mod config;
pub mod error;
pub mod http;
pub mod manager;
pub mod persist;
pub mod progress;
pub mod types;

pub use config::Config;
pub use error::{BuddyError, ErrorInfo};
pub use manager::Command;
pub use types::*;

use reqwest::header::HeaderMap;
use tokio::sync::{broadcast, mpsc, oneshot};

pub struct Engine;

#[derive(Clone)]
pub struct EngineHandle {
    tx: mpsc::UnboundedSender<Command>,
    client: reqwest::Client,
    ua: String,
}

impl Engine {
    /// Spawns the manager on the current tokio runtime.
    pub fn start(cfg: Config) -> (EngineHandle, broadcast::Receiver<Event>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let (evt, evt_rx) = broadcast::channel(4096);
        let handle = EngineHandle { tx, client: http::probe_client(&cfg.user_agent), ua: cfg.user_agent.clone() };
        tokio::spawn(manager::Manager::run(cfg, evt, rx));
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

    pub fn remove(&self, ids: Vec<DownloadId>, delete_file: bool) -> error::Result<()> {
        self.send(Command::Remove { ids, delete_file })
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

    /// Asks the server about a link (15 s budget). The suggested name is unique inside `dir`.
    pub async fn probe(&self, url: &str, headers: &[(String, String)], dir: &std::path::Path) -> error::Result<ProbeInfo> {
        let h: HeaderMap = http::header_map(headers);
        let mut p = tokio::time::timeout(std::time::Duration::from_secs(15), http::probe(&self.client, url, &h)).await.map_err(|_| BuddyError::Timeout)??;
        p.suggested_name = http::naming::unique_path(dir, &p.suggested_name).file_name().unwrap().to_string_lossy().into_owned();
        Ok(p)
    }

    /// Pauses everything, waits for the tasks to stop and saves.
    pub async fn shutdown(&self) {
        let (r, rx) = oneshot::channel();
        if self.send(Command::Shutdown(r)).is_ok() {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(5), rx).await;
        }
    }

    pub fn user_agent(&self) -> &str {
        &self.ua
    }
}
