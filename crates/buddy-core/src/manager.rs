//! The Manager owns every download. The UI sends commands in and listens to events out.
use crate::config::Config;
use crate::error::{BuddyError, Result};
use crate::http::{self, naming, task::*};
use crate::progress::{eta, SpeedMeter};
use crate::types::*;
use std::{collections::HashMap, path::PathBuf, sync::Arc, time::{Duration, Instant}};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

pub enum Command {
    Add { req: AddRequest, reply: oneshot::Sender<Result<DownloadId>> },
    Pause(Vec<DownloadId>),
    Resume(Vec<DownloadId>),
    Remove { ids: Vec<DownloadId>, delete_file: bool },
    SetConfig(Config),
    List(oneshot::Sender<Vec<DownloadView>>),
    Shutdown(oneshot::Sender<()>),
}

struct Run {
    cancel: CancellationToken,
    ctx: Option<Arc<TaskCtx>>,
}

struct Entry {
    rec: DownloadRecord,
    run: Option<Run>,
    meter: SpeedMeter,
    speed: u64,
    restart: bool,          // resume pressed while the old task was still winding down
    removing: Option<bool>, // remove pressed while running: delete files when the task exits
}

pub struct Manager {
    cfg: Config,
    entries: HashMap<DownloadId, Entry>,
    order: Vec<DownloadId>,
    evt: broadcast::Sender<Event>,
    task_tx: mpsc::UnboundedSender<TaskMsg>,
}

impl Manager {
    pub async fn run(cfg: Config, evt: broadcast::Sender<Event>, mut cmd_rx: mpsc::UnboundedReceiver<Command>) {
        let (task_tx, mut task_rx) = mpsc::unbounded_channel();
        let mut m = Manager { cfg, entries: HashMap::new(), order: vec![], evt, task_tx };
        m.load();
        m.schedule();
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        let mut shutdown: Option<oneshot::Sender<()>> = None;
        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => match cmd {
                    None => break,
                    Some(Command::Shutdown(ack)) => {
                        for e in m.entries.values() { if let Some(r) = &e.run { r.cancel.cancel(); } }
                        shutdown = Some(ack);
                    }
                    Some(c) => m.on_command(c),
                },
                Some(msg) = task_rx.recv() => m.on_task(msg),
                _ = tick.tick() => m.tick(),
            }
            if shutdown.is_some() && m.entries.values().all(|e| e.run.is_none()) {
                m.save();
                let _ = shutdown.take().unwrap().send(());
                break;
            }
        }
    }

    fn on_command(&mut self, c: Command) {
        match c {
            Command::Add { req, reply } => {
                let _ = reply.send(self.on_add(req));
            }
            Command::Pause(ids) => ids.into_iter().for_each(|i| self.on_pause(i)),
            Command::Resume(ids) => ids.into_iter().for_each(|i| self.on_resume(i)),
            Command::Remove { ids, delete_file } => ids.into_iter().for_each(|i| self.on_remove(i, delete_file)),
            Command::SetConfig(c) => {
                self.cfg = c;
                self.schedule();
            }
            Command::List(r) => {
                let _ = r.send(self.order.iter().map(|i| self.view(&self.entries[i])).collect());
            }
            Command::Shutdown(_) => {}
        }
    }

    fn on_add(&mut self, req: AddRequest) -> Result<DownloadId> {
        http::check_url(&req.url)?;
        let dir = req.dir.clone().unwrap_or_else(|| self.cfg.download_dir.clone());
        std::fs::create_dir_all(&dir)?;
        let file_name = req.file_name.as_deref().filter(|n| !n.trim().is_empty()).map(|n| naming::unique_path(&dir, &naming::sanitize(n)).file_name().unwrap().to_string_lossy().into_owned()).unwrap_or_default();
        let id = DownloadId::new_v4();
        let rec = DownloadRecord {
            id,
            url: req.url.trim().into(),
            final_url: None,
            file_name,
            dir,
            size: None,
            ranges: false,
            etag: None,
            last_modified: None,
            connections: req.connections.unwrap_or(self.cfg.max_connections).clamp(1, 16),
            segments: vec![],
            state: if req.start { State::Queued } else { State::Paused },
            error: None,
            created_at: now_secs(),
            completed_at: None,
            headers: req.headers,
            source: req.source,
        };
        let e = Entry { rec, run: None, meter: SpeedMeter::new(0), speed: 0, restart: false, removing: None };
        let v = self.view(&e);
        self.entries.insert(id, e);
        self.order.push(id);
        let _ = self.evt.send(Event::Added(v));
        self.save();
        self.schedule();
        Ok(id)
    }

    fn on_pause(&mut self, id: DownloadId) {
        let Some(e) = self.entries.get_mut(&id) else { return };
        e.restart = false;
        match e.rec.state {
            State::Queued => self.set_state(id, State::Paused, None),
            State::Probing | State::Downloading => {
                if let Some(r) = &e.run {
                    r.cancel.cancel();
                }
                self.set_state(id, State::Paused, None);
            }
            _ => {}
        }
    }

    fn on_resume(&mut self, id: DownloadId) {
        let Some(e) = self.entries.get_mut(&id) else { return };
        if !matches!(e.rec.state, State::Paused | State::Failed) {
            return;
        }
        e.restart = e.run.is_some(); // old task still exiting: queue when it's gone
        self.set_state(id, State::Queued, None);
        self.schedule();
    }

    fn on_remove(&mut self, id: DownloadId, delete_file: bool) {
        let Some(e) = self.entries.get_mut(&id) else { return };
        if let Some(r) = &e.run {
            r.cancel.cancel();
            e.removing = Some(delete_file);
        } else {
            Self::delete_files(&e.rec, delete_file);
            self.entries.remove(&id);
        }
        self.order.retain(|i| *i != id);
        let _ = self.evt.send(Event::Removed { id });
        self.save();
        self.schedule();
    }

    fn delete_files(rec: &DownloadRecord, delete_final: bool) {
        if !rec.file_name.is_empty() {
            let _ = std::fs::remove_file(rec.dir.join(format!("{}{}", rec.file_name, naming::PART_SUFFIX)));
            if delete_final {
                let _ = std::fs::remove_file(rec.dir.join(&rec.file_name));
            }
        }
    }

    fn on_task(&mut self, msg: TaskMsg) {
        match msg {
            TaskMsg::Info(id, i) => {
                let Some(e) = self.entries.get_mut(&id) else { return };
                let r = &mut e.rec;
                r.final_url = Some(i.final_url);
                r.file_name = i.file_name;
                r.size = i.size;
                r.ranges = i.ranges;
                r.etag = i.etag;
                r.last_modified = i.last_modified;
                r.segments = i.segments;
                e.meter.reset(r.segments.iter().map(|s| s.done).sum());
                if e.rec.state == State::Probing {
                    self.set_state(id, State::Downloading, None);
                }
            }
            TaskMsg::Started(id, ctx) => {
                if let Some(r) = self.entries.get_mut(&id).and_then(|e| e.run.as_mut()) {
                    r.ctx = Some(ctx);
                }
            }
            TaskMsg::Exit(id, outcome) => self.on_exit(id, outcome),
        }
    }

    fn on_exit(&mut self, id: DownloadId, outcome: Outcome) {
        let Some(e) = self.entries.get_mut(&id) else { return };
        e.run = None;
        e.speed = 0;
        if let Some(delete) = e.removing {
            Self::delete_files(&e.rec, delete);
            self.entries.remove(&id);
            return self.schedule();
        }
        let user_paused = e.rec.state == State::Paused;
        match outcome {
            Outcome::Completed { file_name, size } => {
                e.rec.file_name = file_name;
                e.rec.size = Some(size);
                e.rec.segments.clear();
                e.rec.completed_at = Some(now_secs());
                self.set_state(id, State::Completed, None);
            }
            Outcome::Paused(segs) => {
                e.rec.segments = segs;
                if !user_paused && !e.restart {
                    self.set_state(id, State::Paused, None); // paused by shutdown
                } else {
                    self.save();
                }
            }
            Outcome::Failed(err, segs) => {
                e.rec.segments = segs;
                if !user_paused {
                    self.set_state(id, State::Failed, Some(err.info()));
                }
            }
        }
        let e = self.entries.get_mut(&id).unwrap();
        if e.restart {
            e.restart = false;
            if e.rec.state == State::Queued {
                self.save();
            }
        }
        self.schedule();
    }

    /// Starts queued downloads while fewer than `max_active` are running.
    fn schedule(&mut self) {
        let mut running = self.entries.values().filter(|e| e.run.is_some()).count();
        let ids: Vec<_> = self.order.iter().copied().filter(|i| self.entries[i].rec.state == State::Queued && self.entries[i].run.is_none()).collect();
        for id in ids {
            if running >= self.cfg.max_active as usize {
                break;
            }
            self.start_task(id);
            running += 1;
        }
    }

    fn start_task(&mut self, id: DownloadId) {
        let e = self.entries.get_mut(&id).unwrap();
        let r = &e.rec;
        let job = Job {
            id,
            url: r.url.clone(),
            dir: r.dir.clone(),
            file_name: r.file_name.clone(),
            size: r.size,
            etag: r.etag.clone(),
            segments: r.segments.clone(),
            connections: r.connections,
            headers: http::header_map(&r.headers),
            min_segment: self.cfg.min_segment,
            user_agent: self.cfg.user_agent.clone(),
        };
        let cancel = CancellationToken::new();
        e.run = Some(Run { cancel: cancel.clone(), ctx: None });
        let tx = self.task_tx.clone();
        tokio::spawn(async move {
            let out = run_download(job, tx.clone(), cancel).await;
            let _ = tx.send(TaskMsg::Exit(id, out));
        });
        self.set_state(id, State::Probing, None);
    }

    fn set_state(&mut self, id: DownloadId, state: State, error: Option<crate::error::ErrorInfo>) {
        let Some(e) = self.entries.get_mut(&id) else { return };
        e.rec.state = state;
        e.rec.error = error.clone();
        let _ = self.evt.send(Event::State { id, state, error, file_name: Some(e.rec.file_name.clone()), size: e.rec.size });
        self.save();
    }

    fn downloaded(e: &Entry) -> u64 {
        match (&e.run, e.rec.state) {
            (_, State::Completed) => e.rec.size.unwrap_or(0),
            (Some(Run { ctx: Some(c), .. }), _) => c.downloaded(),
            _ => e.rec.segments.iter().map(|s| s.done).sum(),
        }
    }

    fn view(&self, e: &Entry) -> DownloadView {
        let r = &e.rec;
        let downloaded = Self::downloaded(e);
        DownloadView {
            id: r.id,
            url: r.url.clone(),
            file_name: r.file_name.clone(),
            dir: r.dir.clone(),
            size: r.size,
            downloaded,
            speed: e.speed,
            eta_secs: r.size.and_then(|s| eta(s.saturating_sub(downloaded), e.speed)).map(|d| d.as_secs()),
            state: r.state,
            error: r.error.clone(),
            connections_active: e.run.as_ref().and_then(|r| r.ctx.as_ref()).map(|c| c.conns.load(std::sync::atomic::Ordering::Relaxed)).unwrap_or(0),
            resumable: r.ranges,
            created_at: r.created_at,
            completed_at: r.completed_at,
            source: r.source.clone(),
        }
    }

    /// Every 500 ms: one progress batch for all downloading items.
    fn tick(&mut self) {
        let now = Instant::now();
        let mut batch = vec![];
        for e in self.entries.values_mut() {
            if e.rec.state != State::Downloading || e.run.as_ref().is_none_or(|r| r.ctx.is_none()) {
                continue;
            }
            let d = Self::downloaded(e);
            e.speed = e.meter.tick(d, now);
            batch.push(ProgressItem {
                id: e.rec.id,
                downloaded: d,
                speed: e.speed,
                eta_secs: e.rec.size.and_then(|s| eta(s.saturating_sub(d), e.speed)).map(|x| x.as_secs()),
                connections_active: e.run.as_ref().and_then(|r| r.ctx.as_ref()).map(|c| c.conns.load(std::sync::atomic::Ordering::Relaxed)).unwrap_or(0),
            });
        }
        if !batch.is_empty() {
            let _ = self.evt.send(Event::Progress(batch));
        }
    }

    // --- saving (v0.1: one JSON file; replaced by SQLite in v0.2) ---

    fn path(&self) -> Option<PathBuf> {
        self.cfg.data_dir.as_ref().map(|d| d.join("downloads.json"))
    }

    fn save(&self) {
        if let Some(p) = self.path() {
            let recs: Vec<_> = self.order.iter().map(|i| &self.entries[i].rec).collect();
            if let Err(e) = crate::persist::save_all(&p, &recs) {
                tracing::warn!("could not save downloads: {e}");
            }
        }
    }

    fn load(&mut self) {
        let Some(p) = self.path() else { return };
        for mut rec in crate::persist::load_all(&p) {
            if matches!(rec.state, State::Downloading | State::Probing) {
                rec.state = State::Paused;
            }
            self.order.push(rec.id);
            self.entries.insert(rec.id, Entry { rec, run: None, meter: SpeedMeter::new(0), speed: 0, restart: false, removing: None });
        }
    }
}

#[allow(dead_code)]
fn _assert_send(_: &BuddyError) {}
