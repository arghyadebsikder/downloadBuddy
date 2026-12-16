//! BitTorrent through librqbit: one session for the whole app, one folder per torrent.
use crate::error::{BuddyError, Result};
use crate::http::task::Outcome;
use crate::stream::run::Progress;
use crate::types::{AddRequest, Kind, SeedStats};
use librqbit::{
    dht::DhtPersistenceConfig, AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig,
    ListenerOptions, ManagedTorrent, Session, SessionOptions,
};
use serde::{Deserialize, Serialize};
use std::{
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{atomic::Ordering::Relaxed, Arc},
    time::{Duration, Instant},
};
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TorrentFile {
    pub index: usize,
    pub path: String,
    pub size: u64,
}

/// What a magnet link or .torrent file holds, for the file picker.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentInfo {
    pub name: String,
    pub info_hash: String,
    pub files: Vec<TorrentFile>,
    pub total: u64,
    /// Where the .torrent data was saved, so downloading doesn't have to find it again.
    pub torrent_path: String,
}

/// What the user chose (stored in the download's `spec`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TorrentSpec {
    /// None means every file.
    pub files: Option<Vec<usize>>,
    pub torrent_path: Option<String>,
    /// Peers to try first.
    pub peers: Vec<SocketAddr>,
}

/// Lazily started librqbit session, shared by all torrents.
#[derive(Default)]
pub struct Torrents {
    session: OnceCell<Arc<Session>>,
}

fn err(e: impl std::fmt::Display) -> BuddyError {
    BuddyError::Other(format!("Torrent: {e:#}"))
}

impl Torrents {
    async fn session(&self, folder: &Path, dht: bool) -> Result<Arc<Session>> {
        self.session
            .get_or_try_init(|| async {
                std::fs::create_dir_all(folder)?;
                let o = SessionOptions {
                    // On Android it would need a multicast lock.
                    disable_local_service_discovery: !dht || cfg!(target_os = "android"),
                    listen: Some(ListenerOptions {
                        listen_addr: (Ipv4Addr::UNSPECIFIED, 0).into(),
                        ..Default::default()
                    }),
                    // Kept with our own data: the default place isn't writable everywhere.
                    dht: dht.then(|| DhtSessionConfig {
                        persistence: Some(DhtPersistenceConfig {
                            config_filename: Some(folder.join("dht.json")),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                };
                Session::new_with_opts(folder.into(), o).await.map_err(err)
            })
            .await
            .cloned()
    }

    /// Reads a magnet link's or .torrent file's list of files without downloading them.
    pub async fn info(&self, source: Source, save_to: &Path, dht: bool) -> Result<TorrentInfo> {
        let session = self.session(save_to, dht).await?;
        let opts = AddTorrentOptions {
            list_only: true,
            initial_peers: Some(source.peers.clone()),
            ..Default::default()
        };
        let add = source.add()?;
        let r = tokio::time::timeout(
            Duration::from_secs(90),
            session.add_torrent(add, Some(opts)),
        )
        .await
        .map_err(|_| {
            BuddyError::Other(
                "No peers answered with the torrent's details. Try again later.".into(),
            )
        })?
        .map_err(err)?;
        let AddTorrentResponse::ListOnly(l) = r else {
            return Err(BuddyError::Other(
                "This torrent is already being downloaded.".into(),
            ));
        };
        let files: Vec<TorrentFile> = l
            .info
            .iter_file_details()
            .enumerate()
            .map(|(index, f)| TorrentFile {
                index,
                path: f.filename.to_vec().join("/"),
                size: f.len,
            })
            .collect();
        let info_hash = l.info_hash.as_string();
        let dir = save_to.join("torrents");
        std::fs::create_dir_all(&dir)?;
        let torrent_path = dir.join(format!("{info_hash}.torrent"));
        std::fs::write(&torrent_path, &l.torrent_bytes)?;
        Ok(TorrentInfo {
            name: l.info.name_or_else(|| info_hash.clone()).into_owned(),
            total: files.iter().map(|f| f.size).sum(),
            info_hash,
            files,
            torrent_path: torrent_path.to_string_lossy().into_owned(),
        })
    }
}

/// Where the session and saved .torrent files live.
pub fn session_dir(data_dir: Option<&Path>) -> PathBuf {
    data_dir
        .map(|d| d.join("torrent"))
        .unwrap_or_else(|| std::env::temp_dir().join("DownloadBuddy-torrent"))
}

/// The download to add for a torrent whose files were listed with `torrent_info`.
pub fn request(
    info: &TorrentInfo,
    files: Option<Vec<usize>>,
    peers: Vec<SocketAddr>,
    dir: Option<PathBuf>,
    source: Option<String>,
) -> AddRequest {
    let spec = TorrentSpec {
        files,
        torrent_path: Some(info.torrent_path.clone()),
        peers,
    };
    AddRequest {
        url: format!("magnet:?xt=urn:btih:{}", info.info_hash),
        dir,
        file_name: Some(info.name.clone()),
        kind: Kind::Torrent,
        spec: serde_json::to_value(spec).ok(),
        source,
        start: true,
        ..Default::default()
    }
}

/// A magnet link or the bytes of a .torrent file.
pub struct Source {
    pub magnet: Option<String>,
    pub bytes: Option<Vec<u8>>,
    pub peers: Vec<SocketAddr>,
}

impl Source {
    fn add(self) -> Result<AddTorrent<'static>> {
        match (self.bytes, self.magnet) {
            (Some(b), _) => Ok(AddTorrent::from_bytes(b)),
            (None, Some(m)) if m.starts_with("magnet:") => Ok(AddTorrent::from_url(m)),
            _ => Err(BuddyError::Other(
                "That isn't a magnet link or a .torrent file.".into(),
            )),
        }
    }
}

pub struct TorrentJob {
    pub magnet: String,
    pub spec: TorrentSpec,
    /// This torrent's own folder.
    pub folder: PathBuf,
    pub file_name: String,
    /// Stop uploading once this much times the size has been sent (0 = don't upload after finishing).
    pub ratio: f32,
    /// Stop uploading after this long, whatever the ratio (0 = no limit).
    pub seed_minutes: u32,
    pub rate: Option<u64>,
    pub dht: bool,
    pub session_dir: PathBuf,
    pub prog: Arc<Progress>,
}

/// Downloads the torrent. When it should keep uploading afterwards, also returns the `Seeder`
/// to run once the download has been reported.
pub async fn run(
    torrents: Arc<Torrents>,
    job: TorrentJob,
    cancel: CancellationToken,
) -> (Outcome, Option<Seeder>) {
    match run_inner(&torrents, &job, &cancel).await {
        Ok(Some((size, seeder))) => (
            Outcome::Completed {
                file_name: job.file_name,
                size,
                checksum_actual: None,
            },
            seeder,
        ),
        Ok(None) => (Outcome::Paused(vec![]), None),
        Err(e) => (Outcome::Failed(e, vec![]), None),
    }
}

async fn run_inner(
    t: &Torrents,
    j: &TorrentJob,
    cancel: &CancellationToken,
) -> Result<Option<(u64, Option<Seeder>)>> {
    j.prog.set_stage(Some("Looking for peers..."));
    let session = t.session(&j.session_dir, j.dht).await?;
    let source = Source {
        magnet: Some(j.magnet.clone()),
        bytes: j
            .spec
            .torrent_path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok()),
        peers: j.spec.peers.clone(),
    };
    let opts = AddTorrentOptions {
        overwrite: true, // files from an earlier run are checked and continued
        only_files: j.spec.files.clone(),
        output_folder: Some(j.folder.to_string_lossy().into_owned()),
        initial_peers: Some(j.spec.peers.clone()),
        ratelimits: librqbit::limits::LimitsConfig {
            download_bps: j
                .rate
                .and_then(|r| u32::try_from(r).ok())
                .and_then(std::num::NonZeroU32::new),
            upload_bps: None,
        },
        ..Default::default()
    };
    let add = source.add()?;
    let added = tokio::select! {
        _ = cancel.cancelled() => return Ok(None),
        r = session.add_torrent(add, Some(opts)) => r.map_err(err)?,
    };
    let (id, handle) = match added {
        AddTorrentResponse::Added(id, h) => (id, h),
        AddTorrentResponse::AlreadyManaged(..) => {
            return Err(BuddyError::Other(
                "This torrent is already being downloaded.".into(),
            ))
        }
        AddTorrentResponse::ListOnly(_) => {
            return Err(BuddyError::Other("Torrent: nothing to download.".into()))
        }
    };
    let size = loop {
        let s = handle.stats();
        if let Some(e) = s.error {
            let _ = session.delete(id.into(), false).await;
            return Err(err(e));
        }
        // librqbit counts whole pieces; show the sizes of the picked files instead.
        let picked = |i: &usize| j.spec.files.as_ref().is_none_or(|f| f.contains(i));
        let lens: Vec<u64> = handle
            .with_metadata(|m| m.file_infos.iter().map(|f| f.len).collect())
            .unwrap_or_default();
        let total: u64 = lens
            .iter()
            .enumerate()
            .filter(|(i, _)| picked(i))
            .map(|(_, l)| l)
            .sum();
        let done: u64 = s
            .file_progress
            .iter()
            .enumerate()
            .filter(|(i, _)| picked(i))
            .map(|(_, l)| l)
            .sum();
        j.prog.bytes.store(done, Relaxed);
        j.prog.est.store(total, Relaxed);
        if s.finished {
            break total;
        }
        match &s.live {
            Some(l) => j
                .prog
                .set_stage(Some(&format!("{} peers", l.snapshot.peer_stats.live))),
            None => j.prog.set_stage(Some("Checking files...")),
        }
        tokio::select! {
            _ = cancel.cancelled() => {
                let _ = session.delete(id.into(), false).await;
                return Ok(None);
            }
            _ = tokio::time::sleep(Duration::from_millis(300)) => {}
        }
    };
    j.prog.set_stage(None);
    let seeder = if j.ratio > 0.0 {
        *j.prog.seed.lock().unwrap() = Some(SeedStats::default());
        Some(Seeder {
            session,
            id,
            handle,
            size,
            ratio: j.ratio,
            minutes: j.seed_minutes,
            prog: j.prog.clone(),
        })
    } else {
        let _ = session.delete(id.into(), false).await;
        None
    };
    Ok(Some((size, seeder)))
}

/// A finished torrent that is still uploading.
pub struct Seeder {
    session: Arc<Session>,
    id: usize,
    handle: Arc<ManagedTorrent>,
    size: u64,
    ratio: f32,
    minutes: u32,
    prog: Arc<Progress>,
}

impl Seeder {
    /// Uploads until the ratio or the time limit is reached, or `cancel` fires, then takes the
    /// torrent out of the session.
    pub async fn run(self, cancel: CancellationToken) {
        let started = Instant::now();
        let limit = Duration::from_secs(u64::from(self.minutes) * 60);
        let goal = (self.size as f64 * f64::from(self.ratio)) as u64;
        let (mut at, mut sent) = (started, self.handle.stats().uploaded_bytes);
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
            let s = self.handle.stats();
            let now = Instant::now();
            let up_speed = (s.uploaded_bytes.saturating_sub(sent) as f64
                / now.duration_since(at).as_secs_f64().max(0.001))
                as u64;
            (at, sent) = (now, s.uploaded_bytes);
            *self.prog.seed.lock().unwrap() = Some(SeedStats {
                uploaded: sent,
                ratio: (sent as f64 / self.size.max(1) as f64) as f32,
                up_speed,
                peers: s.live.as_ref().map_or(0, |l| l.snapshot.peer_stats.live),
            });
            if sent >= goal
                || (self.minutes > 0 && started.elapsed() >= limit)
                || s.error.is_some()
                || self.session.get(self.id.into()).is_none()
            {
                break;
            }
        }
        let _ = self.session.delete(self.id.into(), false).await;
    }
}
