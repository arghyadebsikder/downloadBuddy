//! The Manager owns every download. The UI sends commands in and listens to events out.
use crate::awake::KeepAwake;
use crate::config::Config;
use crate::error::{BuddyError, ErrorInfo, Result};
use crate::http::{self, naming, task::*};
use crate::limiter::Limiter;
use crate::media::ytdlp::{MediaJob, MediaSpec, Tools};
use crate::media::MediaBackend;
use crate::progress::{eta, SpeedMeter};
use crate::retry::{classify, next_delay, ErrorClass};
use crate::schedule::{self, Action, FinishAction};
use crate::store::Store;
use crate::stream::{self, Progress, StreamJob, StreamSpec};
use crate::torrent::{self, TorrentJob, TorrentSpec, Torrents};
use crate::types::*;
use crate::{category, verify};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

pub enum Command {
    Add {
        req: AddRequest,
        reply: oneshot::Sender<Result<DownloadId>>,
    },
    Pause(Vec<DownloadId>),
    Resume(Vec<DownloadId>),
    StartNow(Vec<DownloadId>),
    Remove {
        ids: Vec<DownloadId>,
        delete_file: bool,
    },
    Reorder {
        ids: Vec<DownloadId>,
        before: Option<DownloadId>,
    },
    SetSpeedLimit {
        id: Option<DownloadId>,
        rate: Option<u64>,
    },
    RefreshLink {
        id: DownloadId,
        url: String,
        headers: Vec<(String, String)>,
        info: ProbeInfo,
        force: bool,
        reply: oneshot::Sender<Result<RefreshOutcome>>,
    },
    /// Ends a live recording and keeps what was saved.
    StopRecording(DownloadId),
    /// Stops uploading finished torrents.
    StopSeeding(Vec<DownloadId>),
    /// Stops everything and starts nothing while there is a reason; `None` releases it.
    SetHold(Option<String>),
    /// The system says the network came or went.
    NetworkChanged(bool),
    /// Where a finished file was published.
    SetLocation {
        id: DownloadId,
        uri: Option<String>,
    },
    SetConfig(Config),
    Schedule(Action),
    List(oneshot::Sender<Vec<DownloadView>>),
    Details(DownloadId, oneshot::Sender<Option<DownloadDetails>>),
    Shutdown(oneshot::Sender<()>),
}

struct Run {
    cancel: CancellationToken,
    ctx: Option<Arc<TaskCtx>>,
    /// Stream and media downloads report through this instead of `ctx`.
    prog: Option<Arc<Progress>>,
    finish: CancellationToken,
}

struct Seed {
    cancel: CancellationToken,
    prog: Arc<Progress>,
}

struct Entry {
    rec: DownloadRecord,
    run: Option<Run>,
    seed: Option<Seed>, // a finished torrent that is still uploading
    meter: SpeedMeter,
    speed: u64,
    restart: bool, // resume pressed while the old task was still winding down
    // Remove pressed while running: what to hand `delete_files` when the task exits.
    removing: Option<Option<bool>>,
    interrupted: bool, // stopped by shutdown: continue on next start
    verify: Option<f32>,
    live: bool, // the last `live` flag the listeners were told
    last_fail_bytes: u64,
    limiter: Arc<Limiter>,
}

pub struct Manager {
    cfg: Config,
    entries: HashMap<DownloadId, Entry>,
    order: Vec<DownloadId>,
    evt: broadcast::Sender<Event>,
    task_tx: mpsc::UnboundedSender<TaskMsg>,
    store: Store,
    global_limit: Arc<Limiter>,
    awake: KeepAwake,
    torrents: Arc<Torrents>,
    backend: Option<Arc<dyn MediaBackend>>,
    /// Why nothing may run right now (waiting for Wi-Fi, the charger...).
    hold: Option<String>,
    net_hosts: Arc<Mutex<HashSet<String>>>,
    net_running: Arc<AtomicBool>,
    online: bool,
    closing: bool,
    schedule_checked: chrono::NaiveDateTime,
    /// What to do when everything a schedule started is done.
    on_finish: FinishAction,
}

impl Manager {
    pub async fn run(
        cfg: Config,
        store: Store,
        evt: broadcast::Sender<Event>,
        mut cmd_rx: mpsc::UnboundedReceiver<Command>,
        torrents: Arc<Torrents>,
        backend: Option<Arc<dyn MediaBackend>>,
    ) {
        let (task_tx, mut task_rx) = mpsc::unbounded_channel();
        let global_limit = Arc::new(Limiter::new(cfg.speed_limit));
        let hold = cfg.hold.clone();
        let mut m = Manager {
            cfg,
            entries: HashMap::new(),
            order: vec![],
            evt,
            task_tx,
            store,
            global_limit,
            awake: KeepAwake::default(),
            torrents,
            backend,
            hold,
            net_hosts: Default::default(),
            net_running: Default::default(),
            online: true,
            closing: false,
            schedule_checked: chrono::Local::now().naive_local(),
            on_finish: FinishAction::Nothing,
        };
        m.load();
        m.schedule();
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        let mut shutdown: Option<oneshot::Sender<()>> = None;
        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => match cmd {
                    None => break,
                    Some(Command::Shutdown(ack)) => {
                        for e in m.entries.values_mut() {
                            if let Some(r) = &e.run { r.cancel.cancel(); e.interrupted = true; }
                            if let Some(s) = &e.seed { s.cancel.cancel(); }
                        }
                        m.closing = true;
                        shutdown = Some(ack);
                    }
                    Some(c) => m.on_command(c),
                },
                Some(msg) = task_rx.recv() => m.on_task(msg),
                _ = tick.tick() => m.tick(),
            }
            if shutdown.is_some()
                && m.entries
                    .values()
                    .all(|e| e.run.is_none() && e.seed.is_none())
            {
                m.store.flush();
                let _ = shutdown.take().unwrap().send(());
                break;
            }
        }
    }

    // ---------- commands ----------

    fn on_command(&mut self, c: Command) {
        match c {
            Command::Add { req, reply } => {
                let _ = reply.send(self.on_add(req));
            }
            Command::Pause(ids) => ids.into_iter().for_each(|i| self.on_pause(i)),
            Command::Resume(ids) => ids.into_iter().for_each(|i| self.on_resume(i)),
            Command::StartNow(ids) => ids.into_iter().for_each(|i| {
                self.on_resume(i);
                if self
                    .entries
                    .get(&i)
                    .is_some_and(|e| e.rec.state == State::Queued && e.run.is_none())
                {
                    self.start_task(i);
                }
            }),
            Command::Remove { ids, delete_file } => {
                ids.into_iter().for_each(|i| self.on_remove(i, delete_file))
            }
            Command::Reorder { ids, before } => self.on_reorder(ids, before),
            Command::SetSpeedLimit { id, rate } => match id {
                None => {
                    self.cfg.speed_limit = rate;
                    self.global_limit.set_rate(rate);
                }
                Some(id) => {
                    if let Some(e) = self.entries.get_mut(&id) {
                        e.rec.speed_limit = rate;
                        e.limiter.set_rate(rate);
                        self.store.save(&e.rec);
                    }
                }
            },
            Command::RefreshLink {
                id,
                url,
                headers,
                info,
                force,
                reply,
            } => {
                let _ = reply.send(self.on_refresh(id, url, headers, info, force));
            }
            Command::StopRecording(id) => {
                if let Some(r) = self.entries.get(&id).and_then(|e| e.run.as_ref()) {
                    r.finish.cancel();
                }
            }
            Command::StopSeeding(ids) => {
                for id in ids {
                    if let Some(s) = self.entries.get(&id).and_then(|e| e.seed.as_ref()) {
                        s.cancel.cancel();
                    }
                }
            }
            Command::SetHold(reason) => self.on_hold(reason),
            Command::NetworkChanged(true) => self.on_online(),
            Command::NetworkChanged(false) => self.set_offline(),
            Command::SetLocation { id, uri } => {
                let Some(e) = self.entries.get_mut(&id).filter(|e| e.removing.is_none()) else {
                    return;
                };
                e.rec.location = uri;
                self.store.save(&e.rec);
                self.changed(id);
            }
            Command::SetConfig(c) => {
                self.global_limit.set_rate(c.speed_limit);
                self.cfg = c;
                self.schedule();
            }
            Command::List(r) => {
                let _ = r.send(
                    self.order
                        .iter()
                        .map(|i| self.view(&self.entries[i]))
                        .collect(),
                );
            }
            Command::Details(id, r) => {
                let _ = r.send(self.entries.get(&id).map(|e| self.details(e)));
            }
            Command::Schedule(a) => self.on_schedule(a),
            Command::Shutdown(_) => {}
        }
    }

    fn on_add(&mut self, req: AddRequest) -> Result<DownloadId> {
        if req.kind != Kind::Torrent {
            http::check_url(&req.url)?;
        } else if !req.url.starts_with("magnet:") {
            return Err(BuddyError::Other("That isn't a magnet link.".into()));
        }
        let mut dir = req
            .dir
            .clone()
            .unwrap_or_else(|| self.cfg.download_dir.clone());
        // The default folder is sorted into Video, Music, Documents, Compressed, Programs...
        // A folder picked by hand is used as it is. A name that isn't known yet is sorted
        // once the server has answered (see the http task).
        let name = req.file_name.as_deref().map(str::trim).unwrap_or("");
        if req.kind != Kind::Torrent
            && self.cfg.category_folders
            && !name.is_empty()
            && category::same_dir(&dir, &self.cfg.download_dir)
        {
            dir = category::sorted_dir(&dir, name, None);
        }
        std::fs::create_dir_all(&dir)?;
        // "Replace": the person chose to overwrite a file of this name, so remove it now and the
        // name is free again. A download still in progress under that name is left alone.
        if req.replace_existing && req.kind != Kind::Torrent {
            if let Some(n) = req
                .file_name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
            {
                let old = dir.join(naming::sanitize(n));
                let in_use = self.entries.values().any(|e| {
                    e.rec.dir == dir
                        && e.rec.file_name == naming::sanitize(n)
                        && e.rec.state != State::Completed
                });
                if old.is_file() && !in_use {
                    std::fs::remove_file(&old)?;
                }
            }
        }
        let file_name = req
            .file_name
            .as_deref()
            .filter(|n| !n.trim().is_empty())
            .map(|n| {
                let n = naming::sanitize(n);
                let path = match req.kind {
                    Kind::Media => self.video_path(&dir, &n, req.spec.as_ref()),
                    _ => naming::unique_path(&dir, &n),
                };
                path.file_name().unwrap().to_string_lossy().into_owned()
            })
            .unwrap_or_default();
        if req.kind == Kind::Torrent {
            if file_name.is_empty() {
                return Err(BuddyError::Other("The torrent has no name.".into()));
            }
            std::fs::create_dir_all(dir.join(&file_name))?; // claim the folder
        }
        let checksum = req
            .checksum
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .map(|c| verify::parse_user_checksum(c).ok_or_else(|| BuddyError::Other("That checksum isn't valid. Use an MD5, SHA-1, SHA-256 or SHA-512 hex string.".into())))
            .transpose()?;
        let id = DownloadId::new_v4();
        let queue_pos = self
            .entries
            .values()
            .map(|e| e.rec.queue_pos)
            .fold(0.0, f64::max)
            + 1.0;
        let rec = DownloadRecord {
            id,
            url: req.url.trim().into(),
            final_url: None,
            category: if file_name.is_empty() {
                Category::Other
            } else {
                category::category_for(&file_name, None)
            },
            file_name,
            dir,
            size: None,
            ranges: false,
            etag: None,
            last_modified: None,
            mime: None,
            connections: req
                .connections
                .unwrap_or(self.cfg.max_connections)
                .clamp(1, 16),
            speed_limit: None,
            segments: vec![],
            state: if req.start || req.start_now {
                State::Queued
            } else {
                State::Paused
            },
            error: None,
            wait_reason: None,
            attempts: 0,
            next_retry_at: None,
            checksum,
            checksum_actual: None,
            queue_pos,
            created_at: now_secs(),
            completed_at: None,
            headers: req.headers,
            source: req.source,
            kind: req.kind,
            spec: req.spec,
            location: None,
        };
        self.insert(rec);
        let v = self.view(&self.entries[&id]);
        let _ = self.evt.send(Event::Added(v));
        self.log(
            id,
            "info",
            format!(
                "added: {}",
                self.entries[&id].rec.url.split('?').next().unwrap_or("")
            ),
        );
        if req.start_now && self.hold.is_none() {
            self.start_task(id);
        } else {
            self.schedule();
        }
        Ok(id)
    }

    fn insert(&mut self, rec: DownloadRecord) {
        let id = rec.id;
        self.store.save(&rec);
        let limiter = Arc::new(Limiter::new(rec.speed_limit));
        self.entries.insert(
            id,
            Entry {
                rec,
                run: None,
                seed: None,
                meter: SpeedMeter::new(0),
                speed: 0,
                restart: false,
                removing: None,
                interrupted: false,
                verify: None,
                live: false,
                last_fail_bytes: 0,
                limiter,
            },
        );
        self.order.push(id);
    }

    fn on_pause(&mut self, id: DownloadId) {
        let Some(e) = self.entries.get_mut(&id) else {
            return;
        };
        e.restart = false;
        if matches!(
            e.rec.state,
            State::Queued | State::Probing | State::Downloading | State::Verifying | State::Waiting
        ) {
            if let Some(r) = &e.run {
                r.cancel.cancel();
            }
            e.rec.next_retry_at = None;
            e.rec.wait_reason = None;
            self.set_state(id, State::Paused, None);
        }
    }

    /// Resume / retry: Paused, Failed, Link expired and Waiting downloads go back to the queue.
    fn on_resume(&mut self, id: DownloadId) {
        let Some(e) = self.entries.get_mut(&id) else {
            return;
        };
        if !matches!(
            e.rec.state,
            State::Paused | State::Failed | State::LinkExpired | State::Waiting
        ) {
            return;
        }
        e.restart = e.run.is_some(); // old task still exiting: queue when it's gone
        e.rec.attempts = 0;
        e.rec.next_retry_at = None;
        e.rec.wait_reason = None;
        if e.rec.state == State::Failed
            && e.rec.error.as_ref().is_some_and(|x| x.code == "E_CHECKSUM")
        {
            e.rec.segments.clear(); // the bytes were bad: start over
        }
        self.set_state(id, State::Queued, None);
        self.schedule();
    }

    /// Like `naming::unique_path` for a video, whose working files are named after the part
    /// before the extension. One added before its title was known is "video" like every other
    /// such one until it finishes, so none of them may share that part with an unfinished video.
    fn video_path(&self, dir: &Path, name: &str, spec: Option<&serde_json::Value>) -> PathBuf {
        fn stem(n: &str) -> &str {
            n.rsplit_once('.').map_or(n, |(s, _)| s)
        }
        let untitled = |s: Option<&serde_json::Value>| {
            s.and_then(|s| s.get("title")?.as_str())
                .is_none_or(|t| t.trim().is_empty())
        };
        let shared = |n: &str| {
            self.entries.values().any(|e| {
                e.rec.kind == Kind::Media
                    && e.rec.state != State::Completed
                    && e.rec.dir == dir
                    && stem(&e.rec.file_name).eq_ignore_ascii_case(stem(n))
                    && (untitled(spec) || untitled(e.rec.spec.as_ref()))
            })
        };
        let ext = &name[stem(name).len()..];
        (0..)
            .map(|i| match i {
                0 => name.to_string(),
                _ => format!("{} {i}{ext}", stem(name)),
            })
            .find(|n| !shared(n) && naming::unique_path(dir, n) == dir.join(n))
            .map(|n| dir.join(n))
            .unwrap()
    }

    fn on_remove(&mut self, id: DownloadId, delete_file: bool) {
        // None: nothing under this name is this one's to delete any more.
        let delete = (!self.name_reused(id)).then_some(delete_file);
        let Some(e) = self.entries.get_mut(&id).filter(|e| e.removing.is_none()) else {
            return;
        };
        if let Some(r) = &e.run {
            r.cancel.cancel();
        }
        if let Some(s) = &e.seed {
            s.cancel.cancel();
        }
        if e.run.is_some() || e.seed.is_some() {
            e.removing = Some(delete); // once the files are no longer in use
        } else {
            Self::delete_files(&e.rec, delete);
            self.entries.remove(&id);
        }
        self.order.retain(|i| *i != id);
        self.store.delete(id);
        let _ = self.evt.send(Event::Removed { id });
        self.schedule();
    }

    /// Whether the files under this download's name are another's by now: one added after it,
    /// or, while this one is unfinished, one that has already been writing them.
    fn name_reused(&self, id: DownloadId) -> bool {
        let Some(me) = self.entries.get(&id).map(|e| &e.rec) else {
            return false;
        };
        let mut later = false;
        !me.file_name.is_empty()
            && self.order.iter().any(|i| {
                if *i == id {
                    later = true;
                    return false;
                }
                let o = &self.entries[i];
                o.rec.location.is_none()
                    && o.rec.dir == me.dir
                    && o.rec.file_name == me.file_name
                    && (later
                        || me.state != State::Completed
                            && (o.run.is_some() || !o.rec.segments.is_empty()))
            })
    }

    fn delete_files(rec: &DownloadRecord, delete: Option<bool>) {
        let Some(delete_final) = delete else {
            return;
        };
        // A published file was moved away: its name is free and may be a newer download's by now.
        let delete_final = delete_final && rec.location.is_none();
        if rec.kind == Kind::Torrent {
            // The folder was made for this torrent alone.
            if delete_final && !rec.file_name.is_empty() {
                let _ = std::fs::remove_dir_all(rec.dir.join(&rec.file_name));
            }
            return;
        }
        // A finished download has no partial files: any under its name are a newer one's.
        if rec.state == State::Completed {
            if delete_final && !rec.file_name.is_empty() {
                let _ = std::fs::remove_file(rec.dir.join(&rec.file_name));
            }
            return;
        }
        if rec.kind != Kind::Http && !rec.file_name.is_empty() {
            // A segment still being written can hold the folder open for a moment: retry.
            let work = stream::run::work_dir(&rec.dir, &rec.file_name);
            let _ = std::fs::remove_dir_all(&work);
            if work.exists() {
                std::thread::spawn(move || {
                    for _ in 0..20 {
                        std::thread::sleep(Duration::from_millis(100));
                        if std::fs::remove_dir_all(&work).is_ok() {
                            break;
                        }
                    }
                });
            }
            // yt-dlp's leftovers: name.f137.mp4.part, name.mp4.part, name.mp4.ytdl
            let stem = rec
                .file_name
                .rsplit_once('.')
                .map_or(&*rec.file_name, |(s, _)| s);
            if let Ok(rd) = std::fs::read_dir(&rec.dir) {
                for f in rd.flatten() {
                    let n = f.file_name().to_string_lossy().into_owned();
                    if n.starts_with(&format!("{stem}."))
                        && (n.ends_with(".part") || n.ends_with(".ytdl"))
                    {
                        let _ = std::fs::remove_file(f.path());
                    }
                }
            }
        }
        if !rec.file_name.is_empty() {
            let _ = std::fs::remove_file(rec.dir.join(format!(
                "{}{}",
                rec.file_name,
                naming::PART_SUFFIX
            )));
            if delete_final {
                let _ = std::fs::remove_file(rec.dir.join(&rec.file_name));
            }
        }
    }

    /// Moves `ids` in front of `before` (or to the end) by choosing positions between the neighbours.
    fn on_reorder(&mut self, ids: Vec<DownloadId>, before: Option<DownloadId>) {
        let mut others: Vec<(f64, DownloadId)> = self
            .entries
            .values()
            .filter(|e| !ids.contains(&e.rec.id))
            .map(|e| (e.rec.queue_pos, e.rec.id))
            .collect();
        others.sort_by(|a, b| a.0.total_cmp(&b.0));
        let idx = before
            .and_then(|b| others.iter().position(|o| o.1 == b))
            .unwrap_or(others.len());
        let n = ids.len() as f64;
        let (lo, hi) = match (
            idx.checked_sub(1).map(|i| others[i].0),
            others.get(idx).map(|o| o.0),
        ) {
            (Some(l), Some(h)) => (l, h),
            (Some(l), None) => (l, l + n + 1.0),
            (None, Some(h)) => (h - n - 1.0, h),
            (None, None) => (0.0, n + 1.0),
        };
        for (k, id) in ids.iter().enumerate() {
            if let Some(e) = self.entries.get_mut(id) {
                e.rec.queue_pos = lo + (hi - lo) * (k as f64 + 1.0) / (n + 1.0);
                self.store.save(&e.rec);
                let v = self.view(&self.entries[id]);
                let _ = self.evt.send(Event::State(v));
            }
        }
        self.schedule();
    }

    /// Accepts a fresh link only if it points at the same file (unless `force`, which restarts).
    fn on_refresh(
        &mut self,
        id: DownloadId,
        url: String,
        headers: Vec<(String, String)>,
        info: ProbeInfo,
        force: bool,
    ) -> Result<RefreshOutcome> {
        http::check_url(&url)?;
        let Some(e) = self.entries.get_mut(&id) else {
            return Err(BuddyError::Other(
                "That download is no longer in the list.".into(),
            ));
        };
        let r = &mut e.rec;
        if !force {
            let mismatch = match (r.size, info.size) {
                (Some(a), Some(b)) if a != b => Some(format!(
                    "This link points to a different file ({} instead of {}).",
                    crate::fmt_size(b),
                    crate::fmt_size(a)
                )),
                _ if matches!((&r.etag, &info.etag), (Some(a), Some(b)) if a != b) => Some(
                    "The file on this link is a different version (its ETag differs).".to_string(),
                ),
                _ if r.etag.is_none()
                    && matches!((&r.last_modified, &info.last_modified), (Some(a), Some(b)) if a != b) =>
                {
                    Some("The file on this link was modified at a different time.".to_string())
                }
                _ => None,
            };
            if let Some(reason) = mismatch {
                return Ok(RefreshOutcome::Mismatch { reason });
            }
        } else {
            r.segments.clear();
            r.size = info.size;
            r.etag = info.etag.clone();
            r.last_modified = info.last_modified.clone();
            Self::delete_files(r, Some(false));
        }
        r.url = url.trim().into();
        r.final_url = Some(info.final_url);
        if !headers.is_empty() {
            r.headers = headers;
        }
        r.attempts = 0;
        r.next_retry_at = None;
        r.wait_reason = None;
        self.log(id, "info", "link refreshed".into());
        let e = self.entries.get_mut(&id).unwrap();
        if matches!(
            e.rec.state,
            State::LinkExpired | State::Failed | State::Waiting | State::Paused
        ) {
            e.restart = e.run.is_some();
            self.set_state(id, State::Queued, None);
            self.schedule();
        }
        Ok(RefreshOutcome::Accepted)
    }

    // ---------- task messages ----------

    fn on_task(&mut self, msg: TaskMsg) {
        match msg {
            TaskMsg::Info(id, i) => {
                let Some(e) = self.entries.get_mut(&id) else {
                    return;
                };
                let r = &mut e.rec;
                r.final_url = Some(i.final_url);
                r.file_name = i.file_name;
                r.dir = i.dir;
                r.category = i.category;
                r.mime = i.mime;
                r.size = i.size;
                r.ranges = i.ranges;
                r.etag = i.etag;
                r.last_modified = i.last_modified;
                r.segments = i.segments;
                if r.checksum.is_none() {
                    r.checksum = i.checksum;
                }
                e.meter.reset(r.segments.iter().map(|s| s.done).sum());
                if e.rec.state == State::Probing {
                    self.set_state(id, State::Downloading, None);
                }
            }
            TaskMsg::Running(id) => {
                if self
                    .entries
                    .get(&id)
                    .is_some_and(|e| e.rec.state == State::Probing)
                {
                    self.set_state(id, State::Downloading, None);
                }
            }
            TaskMsg::Started(id, ctx) => {
                if let Some(r) = self.entries.get_mut(&id).and_then(|e| e.run.as_mut()) {
                    r.ctx = Some(ctx);
                }
            }
            TaskMsg::Verifying(id, p) => {
                let Some(e) = self.entries.get_mut(&id) else {
                    return;
                };
                // Not after a pause: a late message would undo it.
                let going = matches!(
                    e.rec.state,
                    State::Probing | State::Downloading | State::Verifying
                );
                if e.run.is_none() || !going {
                    return;
                }
                e.verify = Some(p);
                if e.rec.state != State::Verifying {
                    self.set_state(id, State::Verifying, None);
                }
                let _ = self.evt.send(Event::Verify { id, progress: p });
            }
            TaskMsg::Notice(id, message) => {
                let _ = self.evt.send(Event::Notice { id, message });
            }
            TaskMsg::Online => self.on_online(),
            TaskMsg::SeedEnded(id) => self.on_seed_ended(id),
            TaskMsg::Exit(id, outcome) => self.on_exit(id, outcome),
        }
    }

    fn on_exit(&mut self, id: DownloadId, outcome: Outcome) {
        let held = self.hold.is_some() || self.closing;
        let Some(e) = self.entries.get_mut(&id) else {
            return;
        };
        let run = e.run.take();
        e.speed = 0;
        e.verify = None;
        if matches!(outcome, Outcome::Completed { .. }) {
            if let Some(Run {
                cancel,
                prog: Some(prog),
                ..
            }) = run
            {
                if prog.seed.lock().unwrap().is_some() {
                    if held {
                        cancel.cancel();
                    }
                    e.seed = Some(Seed { cancel, prog });
                }
            }
        }
        if let Some(delete) = e.removing {
            // It may have saved under another name than it began with (a video's title, found at
            // the end): that file is the one to delete.
            if let Outcome::Completed { file_name, .. } = &outcome {
                e.rec.file_name = file_name.clone();
                e.rec.state = State::Completed;
            }
            if e.seed.is_none() {
                Self::delete_files(&e.rec, delete);
                self.entries.remove(&id);
            } else {
                e.rec.state = State::Completed; // on_seed_ended finishes the job
            }
            return self.schedule();
        }
        // Paused or held on purpose (a running download is in neither state).
        let stopped = matches!(e.rec.state, State::Paused | State::Waiting);
        match outcome {
            Outcome::Completed {
                file_name,
                size,
                checksum_actual,
            } => {
                e.rec.file_name = file_name;
                e.rec.size = Some(size);
                e.rec.segments.clear();
                e.rec.headers.clear(); // cookies are not kept after the download
                e.rec.attempts = 0;
                e.rec.checksum_actual = checksum_actual;
                e.rec.completed_at = Some(now_secs());
                self.set_state(id, State::Completed, None);
            }
            // Resumed while the old task was still winding down: back in the queue.
            Outcome::Paused(segs) | Outcome::Failed(_, segs) if e.restart => {
                if !e.rec.segments.is_empty() {
                    e.rec.segments = segs; // (empty: a forced new link starts from zero)
                }
                self.set_state(id, State::Queued, None);
            }
            Outcome::Paused(segs) => {
                e.rec.segments = segs.clone();
                if stopped {
                    self.store.checkpoint(id, segs);
                } else {
                    // Stopped by shutdown: come back and continue on its own (if allowed).
                    let next = if e.interrupted && self.cfg.auto_resume {
                        State::Queued
                    } else {
                        State::Paused
                    };
                    self.set_state(id, next, None);
                }
            }
            Outcome::Failed(err, segs) => {
                e.rec.segments = segs;
                if !stopped {
                    self.on_failure(id, err);
                }
            }
        }
        if let Some(e) = self.entries.get_mut(&id) {
            e.restart = false;
        }
        self.schedule();
    }

    fn on_seed_ended(&mut self, id: DownloadId) {
        let Some(e) = self.entries.get_mut(&id) else {
            return;
        };
        e.seed = None;
        if let Some(delete) = e.removing {
            Self::delete_files(&e.rec, delete);
            self.entries.remove(&id);
        } else {
            self.changed(id);
        }
    }

    // ---------- holds ----------

    fn on_hold(&mut self, reason: Option<String>) {
        self.hold = reason;
        if self.hold.is_some() {
            for e in self.entries.values() {
                if let Some(s) = &e.seed {
                    s.cancel.cancel(); // uploading would use the same network and battery
                }
            }
        } else {
            for id in self.order.clone() {
                let e = self.entries.get_mut(&id).unwrap();
                if e.rec.state == State::Waiting
                    && e.rec.wait_reason == Some(WaitReason::Constraint)
                {
                    e.restart = e.run.is_some();
                    self.set_state(id, State::Queued, None);
                }
            }
        }
        self.schedule();
    }

    /// Makes everything that is running or about to wait for the hold to be released.
    fn hold_back(&mut self) {
        let message = match self.hold.as_deref() {
            Some("wifi") => "Waiting for Wi-Fi.",
            Some("charging") => "Waiting for the charger.",
            _ => "Waiting for your download conditions.",
        };
        let info = ErrorInfo {
            code: "E_CONSTRAINT".into(),
            message: message.into(),
        };
        for id in self.order.clone() {
            let e = self.entries.get_mut(&id).unwrap();
            let affected = match e.rec.state {
                State::Queued | State::Probing | State::Downloading | State::Verifying => true,
                // Already held, for another reason than now.
                State::Waiting => {
                    e.rec.wait_reason == Some(WaitReason::Constraint)
                        && e.rec.error.as_ref() != Some(&info)
                }
                _ => false,
            };
            if !affected {
                continue;
            }
            if let Some(r) = &e.run {
                r.cancel.cancel();
            }
            e.restart = false;
            e.rec.next_retry_at = None;
            e.rec.wait_reason = Some(WaitReason::Constraint);
            self.set_state(id, State::Waiting, Some(info.clone()));
        }
    }

    /// The error classification table of the guide, applied.
    fn on_failure(&mut self, id: DownloadId, err: BuddyError) {
        let e = self.entries.get_mut(&id).unwrap();
        let bytes: u64 = e.rec.segments.iter().map(|s| s.done).sum();
        if bytes > e.last_fail_bytes {
            e.rec.attempts = 0; // progress was made since the last failure
        }
        e.last_fail_bytes = bytes;
        e.rec.attempts += 1;
        let started = !e.rec.segments.is_empty() || e.rec.size.is_some();
        let (attempts, limit) = (e.rec.attempts, self.cfg.retry_attempts);
        let class = classify(&err, started);
        self.log(
            id,
            "error",
            format!("{err} ({class:?}, attempt {attempts})"),
        );
        let out_of_tries = limit != 0 && attempts > limit;
        let e = self.entries.get_mut(&id).unwrap();
        match class {
            ErrorClass::Fatal => self.set_state(id, State::Failed, Some(err.info())),
            ErrorClass::LinkExpired => self.set_state(id, State::LinkExpired, Some(err.info())),
            ErrorClass::FileChanged => {
                if attempts > 3 {
                    return self.set_state(id, State::Failed, Some(err.info()));
                }
                e.rec.segments.clear();
                Self::delete_files(&e.rec, Some(false));
                let _ = self.evt.send(Event::Notice {
                    id,
                    message: err.message(),
                });
                self.set_state(id, State::Queued, None);
            }
            ErrorClass::DiskFull => {
                e.rec.wait_reason = Some(WaitReason::DiskSpace);
                e.rec.next_retry_at = Some(now_secs() + 30);
                self.set_state(id, State::Waiting, Some(err.info()));
            }
            ErrorClass::Network => {
                if out_of_tries {
                    return self.set_state(id, State::Failed, Some(err.info()));
                }
                e.rec.wait_reason = Some(WaitReason::Network);
                self.wait_for_network(id);
                self.set_state(id, State::Waiting, Some(ErrorInfo { code: "E_NET_OFFLINE".into(), message: "Waiting for the internet connection. The download will continue on its own.".into() }));
            }
            ErrorClass::Transient | ErrorClass::Throttled { .. } => {
                if out_of_tries {
                    return self.set_state(id, State::Failed, Some(err.info()));
                }
                let retry_after = if let ErrorClass::Throttled { retry_after } = &class {
                    Some(retry_after.unwrap_or(Duration::from_secs(30)))
                } else {
                    None
                };
                if matches!(err, BuddyError::Throttled { code: 429, .. }) {
                    e.rec.connections = (e.rec.connections / 2).max(1); // the server wants fewer connections
                } else if bytes == 0 && attempts >= 2 {
                    e.rec.connections = if e.rec.connections > 4 {
                        4
                    } else if e.rec.connections > 2 {
                        2
                    } else {
                        1
                    };
                }
                let d = next_delay(attempts, retry_after);
                e.rec.wait_reason = Some(WaitReason::Retry);
                e.rec.next_retry_at = Some(now_secs() + d.as_secs().max(1) as i64);
                self.set_state(id, State::Waiting, Some(err.info()));
            }
        }
    }

    // ---------- network monitor ----------

    fn wait_for_network(&mut self, id: DownloadId) {
        let url = self.entries[&id].rec.url.clone();
        if let Ok(u) = url::Url::parse(&url) {
            if let (Some(h), Some(p)) = (u.host_str(), u.port_or_known_default()) {
                self.net_hosts.lock().unwrap().insert(format!("{h}:{p}"));
            }
        }
        self.set_offline();
        if !self.net_running.swap(true, SeqCst) {
            let (hosts, running, tx) = (
                self.net_hosts.clone(),
                self.net_running.clone(),
                self.task_tx.clone(),
            );
            tokio::spawn(async move {
                let mut delay = 5;
                loop {
                    tokio::time::sleep(Duration::from_secs(delay)).await;
                    let hs: Vec<String> = hosts.lock().unwrap().iter().cloned().collect();
                    if hs.is_empty() {
                        break;
                    }
                    for h in hs {
                        if matches!(
                            tokio::time::timeout(
                                Duration::from_secs(3),
                                tokio::net::TcpStream::connect(&h)
                            )
                            .await,
                            Ok(Ok(_))
                        ) {
                            running.store(false, SeqCst);
                            let _ = tx.send(TaskMsg::Online);
                            return;
                        }
                    }
                    delay = (delay * 2).min(30);
                }
                running.store(false, SeqCst);
            });
        }
    }

    fn set_offline(&mut self) {
        if self.online {
            self.online = false;
            let _ = self.evt.send(Event::Network { online: false });
        }
    }

    fn on_online(&mut self) {
        self.net_hosts.lock().unwrap().clear();
        if !self.online {
            self.online = true;
            let _ = self.evt.send(Event::Network { online: true });
        }
        let ids: Vec<_> = self
            .order
            .iter()
            .copied()
            .filter(|i| {
                self.entries[i].rec.state == State::Waiting
                    && self.entries[i].rec.wait_reason == Some(WaitReason::Network)
            })
            .collect();
        for id in ids {
            self.entries.get_mut(&id).unwrap().rec.wait_reason = None;
            self.set_state(id, State::Queued, None);
        }
        self.schedule();
    }

    // ---------- scheduling ----------

    /// Starts queued downloads (in queue order) while fewer than `max_active` are running.
    fn schedule(&mut self) {
        if self.closing {
            return;
        }
        if self.hold.is_some() {
            return self.hold_back();
        }
        let mut running = self.entries.values().filter(|e| e.run.is_some()).count();
        let mut ids: Vec<_> = self
            .entries
            .values()
            .filter(|e| e.rec.state == State::Queued && e.run.is_none())
            .map(|e| (e.rec.queue_pos, e.rec.id))
            .collect();
        ids.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, id) in ids {
            if running >= self.cfg.max_active as usize {
                break;
            }
            self.start_task(id);
            running += 1;
        }
    }

    fn start_task(&mut self, id: DownloadId) {
        let e = self.entries.get_mut(&id).unwrap();
        if e.run.is_some() {
            return;
        }
        let cancel = CancellationToken::new();
        let finish = CancellationToken::new();
        let tx = self.task_tx.clone();
        let r = &e.rec;
        let limits = vec![self.global_limit.clone(), e.limiter.clone()];
        match r.kind {
            Kind::Http => {
                let job = Job {
                    id,
                    url: r.url.clone(),
                    dir: r.dir.clone(),
                    default_dir: category::same_dir(&r.dir, &self.cfg.download_dir),
                    file_name: r.file_name.clone(),
                    size: r.size,
                    etag: r.etag.clone(),
                    segments: r.segments.clone(),
                    connections: r.connections,
                    headers: http::header_map(&r.headers),
                    min_segment: self.cfg.min_segment,
                    user_agent: self.cfg.user_agent.clone(),
                    connect_timeout_s: self.cfg.connect_timeout_s,
                    read_timeout_s: self.cfg.read_timeout_s,
                    verify: self.cfg.verify_files,
                    category_folders: self.cfg.category_folders,
                    checksum: r.checksum.clone(),
                    store: self.store.clone(),
                    global_limit: self.global_limit.clone(),
                    item_limit: e.limiter.clone(),
                };
                e.run = Some(Run {
                    cancel: cancel.clone(),
                    ctx: None,
                    prog: None,
                    finish,
                });
                tokio::spawn(async move {
                    let out = run_download(job, tx.clone(), cancel).await;
                    let _ = tx.send(TaskMsg::Exit(id, out));
                });
            }
            Kind::Stream => {
                let prog = Arc::new(Progress::default());
                let spec: StreamSpec = r
                    .spec
                    .clone()
                    .and_then(|v| serde_json::from_value(v).ok())
                    .unwrap_or_default();
                let job = StreamJob {
                    id,
                    url: r.url.clone(),
                    spec,
                    dir: r.dir.clone(),
                    file_name: r.file_name.clone(),
                    connections: r.connections,
                    headers: http::header_map(&r.headers),
                    user_agent: self.cfg.user_agent.clone(),
                    connect_timeout_s: self.cfg.connect_timeout_s,
                    read_timeout_s: self.cfg.read_timeout_s,
                    ffmpeg: self.cfg.ffmpeg_path.clone().or_else(|| {
                        crate::media::tools::find(
                            self.cfg.data_dir.as_deref(),
                            crate::media::tools::Tool::Ffmpeg,
                        )
                    }),
                    ffmpeg_env: self.cfg.ffmpeg_env.clone(),
                    limits,
                    prog: prog.clone(),
                    finish: finish.clone(),
                };
                e.run = Some(Run {
                    cancel: cancel.clone(),
                    ctx: None,
                    prog: Some(prog),
                    finish,
                });
                tokio::spawn(async move {
                    let _ = tx.send(TaskMsg::Running(id));
                    let out = stream::run_stream(job, cancel).await;
                    let _ = tx.send(TaskMsg::Exit(id, out));
                });
            }
            Kind::Torrent => {
                let prog = Arc::new(Progress::default());
                let job = TorrentJob {
                    magnet: r.url.clone(),
                    spec: r
                        .spec
                        .clone()
                        .and_then(|v| serde_json::from_value::<TorrentSpec>(v).ok())
                        .unwrap_or_default(),
                    folder: r.dir.join(&r.file_name),
                    file_name: r.file_name.clone(),
                    ratio: self.cfg.torrent_ratio,
                    seed_minutes: self.cfg.torrent_seed_minutes,
                    rate: r.speed_limit.or(self.cfg.speed_limit),
                    dht: self.cfg.torrent_dht,
                    session_dir: torrent::session_dir(self.cfg.data_dir.as_deref()),
                    prog: prog.clone(),
                };
                e.run = Some(Run {
                    cancel: cancel.clone(),
                    ctx: None,
                    prog: Some(prog),
                    finish,
                });
                let torrents = self.torrents.clone();
                tokio::spawn(async move {
                    let _ = tx.send(TaskMsg::Running(id));
                    let (out, seeder) = torrent::run(torrents, job, cancel.clone()).await;
                    let _ = tx.send(TaskMsg::Exit(id, out));
                    if let Some(s) = seeder {
                        s.run(cancel).await;
                        let _ = tx.send(TaskMsg::SeedEnded(id));
                    }
                });
            }
            Kind::Media => {
                let prog = Arc::new(Progress::default());
                let spec: MediaSpec = r
                    .spec
                    .clone()
                    .and_then(|v| serde_json::from_value(v).ok())
                    .unwrap_or_default();
                let tools = Tools::find(self.cfg.data_dir.as_deref(), self.backend.as_ref());
                e.run = Some(Run {
                    cancel: cancel.clone(),
                    ctx: None,
                    prog: Some(prog.clone()),
                    finish: finish.clone(),
                });
                let ffmpeg = self.cfg.ffmpeg_path.clone();
                let job = tools.map(|tools| MediaJob {
                    ffmpeg: ffmpeg.or_else(|| tools.ffmpeg.clone()),
                    ffmpeg_env: self.cfg.ffmpeg_env.clone(),
                    finish,
                    id,
                    url: r.url.clone(),
                    spec,
                    dir: r.dir.clone(),
                    file_name: r.file_name.clone(),
                    headers: r.headers.clone(),
                    tools,
                    data_dir: self.cfg.data_dir.clone(),
                    rate: self.cfg.speed_limit,
                    connections: r.connections,
                    prog,
                });
                tokio::spawn(async move {
                    let out = match job {
                        Some(job) => {
                            let _ = tx.send(TaskMsg::Running(id));
                            crate::media::ytdlp::run_download(job, cancel).await
                        }
                        None => {
                            Outcome::Failed(crate::media::resolver::err_tools("yt-dlp"), vec![])
                        }
                    };
                    let _ = tx.send(TaskMsg::Exit(id, out));
                });
            }
        }
        e.interrupted = false;
        e.live = false;
        self.set_state(id, State::Probing, None);
    }

    fn set_state(&mut self, id: DownloadId, state: State, error: Option<ErrorInfo>) {
        let Some(e) = self.entries.get_mut(&id) else {
            return;
        };
        e.rec.state = state;
        e.rec.error = error;
        if state != State::Waiting {
            e.rec.next_retry_at = None;
            e.rec.wait_reason = None;
        }
        self.store.save(&e.rec);
        self.changed(id);
        self.log(id, "info", format!("state: {}", state.as_str()));
    }

    /// Sends a fresh view of one download.
    fn changed(&self, id: DownloadId) {
        let v = self.view(&self.entries[&id]);
        let _ = self.evt.send(Event::State(v));
    }

    fn log(&self, id: DownloadId, level: &str, msg: String) {
        self.store.log(id, level, msg);
    }

    // ---------- views ----------

    fn downloaded(e: &Entry) -> u64 {
        match (&e.run, e.rec.state) {
            (_, State::Completed) => e.rec.size.unwrap_or(0),
            (Some(Run { ctx: Some(c), .. }), _) => c.downloaded(),
            (Some(Run { prog: Some(p), .. }), _) => {
                p.bytes.load(std::sync::atomic::Ordering::Relaxed)
            }
            _ => e.rec.segments.iter().map(|s| s.done).sum(),
        }
    }

    fn conns(e: &Entry) -> u8 {
        e.run
            .as_ref()
            .and_then(|r| r.ctx.as_ref())
            .map(|c| c.conns.load(std::sync::atomic::Ordering::Relaxed))
            .unwrap_or(0)
    }

    fn view(&self, e: &Entry) -> DownloadView {
        let r = &e.rec;
        let downloaded = Self::downloaded(e);
        DownloadView {
            id: r.id,
            url: r.url.clone(),
            file_name: r.file_name.clone(),
            dir: r.dir.clone(),
            category: r.category,
            size: Self::size(e),
            downloaded,
            speed: e.speed,
            eta_secs: Self::size(e)
                .and_then(|s| eta(s.saturating_sub(downloaded), e.speed))
                .map(|d| d.as_secs()),
            state: r.state,
            error: r.error.clone(),
            wait_reason: r.wait_reason,
            attempt: r.attempts,
            retry_at: r.next_retry_at,
            verify_progress: e.verify,
            connections_active: Self::conns(e),
            resumable: r.ranges,
            speed_limit: r.speed_limit,
            queue_pos: r.queue_pos,
            created_at: r.created_at,
            completed_at: r.completed_at,
            source: r.source.clone(),
            kind: r.kind,
            stage: Self::prog(e).and_then(|p| p.stage.lock().unwrap().clone()),
            thumbnail: r
                .spec
                .as_ref()
                .and_then(|s| s.get("thumbnail")?.as_str().map(String::from)),
            live: Self::prog(e).is_some_and(|p| p.live.load(std::sync::atomic::Ordering::Relaxed)),
            seeding: Self::seeding(e),
            location: r.location.clone(),
        }
    }

    fn seeding(e: &Entry) -> Option<SeedStats> {
        let s = e.seed.as_ref().filter(|s| !s.cancel.is_cancelled())?;
        *s.prog.seed.lock().unwrap()
    }

    fn prog(e: &Entry) -> Option<&Arc<Progress>> {
        e.run.as_ref().and_then(|r| r.prog.as_ref())
    }

    /// The size to show: the estimate while a stream or media download runs, else what we know.
    fn size(e: &Entry) -> Option<u64> {
        match Self::prog(e).map(|p| p.est.load(std::sync::atomic::Ordering::Relaxed)) {
            Some(est) if est > 0 && e.rec.state != State::Completed => Some(est),
            _ => e.rec.size,
        }
    }

    fn details(&self, e: &Entry) -> DownloadDetails {
        let r = &e.rec;
        let segments = match &e.run {
            Some(Run { ctx: Some(c), .. }) => c.segs.lock().unwrap().clone(),
            _ => r.segments.clone(),
        };
        DownloadDetails {
            view: self.view(e),
            final_url: r.final_url.clone(),
            etag: r.etag.clone(),
            last_modified: r.last_modified.clone(),
            mime: r.mime.clone(),
            checksum_expected: r.checksum.as_ref().map(|c| c.hex.clone()),
            checksum_actual: r.checksum_actual.clone(),
            segments,
            log: self.store.get_log(r.id),
        }
    }

    /// Every 500 ms: one progress batch for all downloading items, retries that are due, keep-awake.
    fn on_schedule(&mut self, action: Action) {
        let ids: Vec<_> = self.order.clone();
        match action {
            Action::Start(then) => {
                for id in ids {
                    if self.entries[&id].rec.state == State::Paused {
                        self.on_resume(id);
                    }
                }
                // Never sleep or shut down when there was nothing to do.
                self.on_finish = if self.busy() {
                    then
                } else {
                    FinishAction::Nothing
                };
            }
            Action::Stop => {
                self.on_finish = FinishAction::Nothing;
                for id in ids {
                    self.on_pause(id);
                }
            }
        }
    }

    fn busy(&self) -> bool {
        self.entries.values().any(|e| {
            matches!(
                e.rec.state,
                State::Queued
                    | State::Probing
                    | State::Downloading
                    | State::Verifying
                    | State::Waiting
            )
        })
    }

    fn check_schedules(&mut self) {
        let now = chrono::Local::now().naive_local();
        if now
            .signed_duration_since(self.schedule_checked)
            .num_seconds()
            .abs()
            >= 5
        {
            for a in schedule::due(&self.cfg.schedules, self.schedule_checked, now) {
                self.on_schedule(a);
            }
            self.schedule_checked = now;
        }
        if self.on_finish != FinishAction::Nothing && !self.busy() {
            let action = std::mem::take(&mut self.on_finish);
            let _ = self.evt.send(Event::QueueFinished { action });
        }
    }

    fn tick(&mut self) {
        self.check_schedules();
        let now = Instant::now();
        let secs = now_secs();
        let due: Vec<_> = self
            .entries
            .values()
            .filter(|e| {
                e.rec.state == State::Waiting && e.rec.next_retry_at.is_some_and(|t| t < secs)
            })
            .map(|e| e.rec.id)
            .collect();
        for id in due {
            self.set_state(id, State::Queued, None);
            self.schedule();
        }
        let mut batch = vec![];
        let mut flipped = vec![];
        for e in self.entries.values_mut() {
            if let Some(seeding) = Self::seeding(e).filter(|_| e.removing.is_none()) {
                batch.push(ProgressItem {
                    id: e.rec.id,
                    downloaded: e.rec.size.unwrap_or(0),
                    size: None,
                    stage: None,
                    speed: 0,
                    eta_secs: None,
                    connections_active: 0,
                    seeding: Some(seeding),
                });
                continue;
            }
            if e.rec.state != State::Downloading
                || e.run
                    .as_ref()
                    .is_none_or(|r| r.ctx.is_none() && r.prog.is_none())
            {
                continue;
            }
            // A stream turns out to be live only after it started: say so, for "Stop recording".
            let live =
                Self::prog(e).is_some_and(|p| p.live.load(std::sync::atomic::Ordering::Relaxed));
            if std::mem::replace(&mut e.live, live) != live {
                flipped.push(e.rec.id);
            }
            let d = Self::downloaded(e);
            e.speed = e.meter.tick(d, now);
            let streamed = Self::prog(e).is_some();
            let size = Self::size(e);
            batch.push(ProgressItem {
                id: e.rec.id,
                downloaded: d,
                size: if streamed { size } else { None },
                stage: Self::prog(e).and_then(|p| p.stage.lock().unwrap().clone()),
                speed: e.speed,
                eta_secs: size
                    .and_then(|s| eta(s.saturating_sub(d), e.speed))
                    .map(|x| x.as_secs()),
                connections_active: Self::conns(e),
                seeding: None,
            });
        }
        if !batch.is_empty() {
            let _ = self.evt.send(Event::Progress(batch));
        }
        flipped.into_iter().for_each(|id| self.changed(id));
        let active = self.entries.values().filter(|e| e.run.is_some()).count();
        self.awake.update(active, self.cfg.keep_awake);
    }

    // ---------- startup ----------

    /// Recovery: whatever was running when we last stopped goes back in the queue (or Paused),
    /// and part files that don't match the saved segments are reset.
    fn load(&mut self) {
        for mut rec in self.store.load_all() {
            if matches!(
                rec.state,
                State::Probing | State::Downloading | State::Verifying | State::Waiting
            ) {
                rec.state = if self.cfg.auto_resume {
                    State::Queued
                } else {
                    State::Paused
                };
                rec.wait_reason = None;
                rec.next_retry_at = None;
            }
            if !rec.segments.is_empty() {
                let part = rec
                    .dir
                    .join(format!("{}{}", rec.file_name, naming::PART_SUFFIX));
                let len = std::fs::metadata(&part).map(|m| m.len()).ok();
                let ok = len.is_some() && (!rec.ranges || len == rec.size);
                if !ok {
                    rec.segments.clear();
                    let _ = std::fs::remove_file(part);
                }
            }
            self.insert(rec);
        }
    }
}
