//! One download, end to end: probe → name → plan → workers → steal → verify → finalize.
use super::{naming, probe, segment, segment_client, writer::PartFile};
use crate::error::BuddyError;
use crate::limiter::Limiter;
use crate::retry::{classify, ErrorClass};
use crate::store::Store;
use crate::types::*;
use crate::{category, diskspace, verify};
use futures_util::StreamExt;
use reqwest::header::{HeaderMap, ACCEPT_ENCODING, IF_RANGE, RANGE};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        atomic::{AtomicU8, Ordering::Relaxed},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::{sync::mpsc::UnboundedSender, task::JoinSet};
use tokio_util::sync::CancellationToken;

/// Sentinel `end` for a download of unknown length.
const UNKNOWN_END: u64 = u64::MAX - 1;

pub struct Job {
    pub id: DownloadId,
    pub url: String,
    pub dir: PathBuf,
    /// The folder is the user's default (so category folders may apply).
    pub default_dir: bool,
    pub file_name: String,
    pub size: Option<u64>,
    pub etag: Option<String>,
    pub segments: Vec<Segment>,
    pub connections: u8,
    pub headers: HeaderMap,
    pub min_segment: u64,
    pub user_agent: String,
    pub connect_timeout_s: u64,
    pub read_timeout_s: u64,
    pub verify: bool,
    pub category_folders: bool,
    pub checksum: Option<Checksum>,
    pub store: Store,
    pub global_limit: Arc<Limiter>,
    pub item_limit: Arc<Limiter>,
}

/// What the task learned; the manager stores it.
pub struct Info {
    pub final_url: String,
    pub file_name: String,
    pub dir: PathBuf,
    pub category: Category,
    pub mime: Option<String>,
    pub size: Option<u64>,
    pub ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub segments: Vec<Segment>,
    pub checksum: Option<Checksum>,
}

pub enum Outcome {
    Completed {
        file_name: String,
        size: u64,
        checksum_actual: Option<String>,
    },
    Paused(Vec<Segment>),
    Failed(BuddyError, Vec<Segment>),
}

pub enum TaskMsg {
    Info(DownloadId, Info),
    Started(DownloadId, Arc<TaskCtx>),
    Verifying(DownloadId, f32),
    Notice(DownloadId, String),
    Exit(DownloadId, Outcome),
    /// A stream or media task started working.
    Running(DownloadId),
    /// A finished torrent stopped uploading.
    SeedEnded(DownloadId),
    Online,
}

pub struct TaskCtx {
    client: reqwest::Client,
    url: String,
    headers: HeaderMap,
    pub segs: Mutex<Vec<Segment>>,
    file: PartFile,
    stop: CancellationToken, // child of the user's pause token; also cancelled on a fatal worker error
    ranges: bool,
    validator: Option<String>, // for If-Range
    limits: [Arc<Limiter>; 2],
    pub conns: AtomicU8,
}

impl TaskCtx {
    pub fn downloaded(&self) -> u64 {
        self.segs.lock().unwrap().iter().map(|s| s.done).sum()
    }
}

#[derive(Debug)]
enum WorkerExit {
    Finished,
    Cancelled,
    Replaced, // watchdog closed a slow connection; reopen it
    FileChanged,
    Error(BuddyError),
}

async fn run_worker(ctx: Arc<TaskCtx>, idx: usize, wc: CancellationToken) -> WorkerExit {
    ctx.conns.fetch_add(1, Relaxed);
    let r = worker(&ctx, idx, &wc).await;
    ctx.conns.fetch_sub(1, Relaxed);
    r
}

async fn worker(ctx: &TaskCtx, idx: usize, wc: &CancellationToken) -> WorkerExit {
    let cancelled = || {
        if ctx.stop.is_cancelled() {
            WorkerExit::Cancelled
        } else {
            WorkerExit::Replaced
        }
    };
    let (start, end) = {
        let s = ctx.segs.lock().unwrap();
        (s[idx].start + s[idx].done, s[idx].end)
    };
    if start > end {
        return WorkerExit::Finished;
    }
    let mut req = ctx
        .client
        .get(&ctx.url)
        .headers(ctx.headers.clone())
        .header(ACCEPT_ENCODING, "identity");
    if ctx.ranges {
        req = req.header(RANGE, format!("bytes={start}-{end}"));
        if let Some(v) = &ctx.validator {
            req = req.header(IF_RANGE, v);
        }
    }
    let resp = tokio::select! {
        r = req.send() => match r { Ok(r) => r, Err(e) => return WorkerExit::Error(e.into()) },
        _ = wc.cancelled() => return cancelled(),
    };
    let code = resp.status().as_u16();
    if ctx.ranges && code == 200 {
        return WorkerExit::FileChanged; // we sent If-Range: the file is not what we started with
    }
    if code != if ctx.ranges { 206 } else { 200 } {
        return WorkerExit::Error(super::status_error(code, resp.headers()));
    }
    let mut pos = start;
    let mut stream = resp.bytes_stream();
    loop {
        let chunk = tokio::select! {
            c = stream.next() => c,
            _ = wc.cancelled() => return cancelled(),
        };
        let Some(chunk) = chunk else { break };
        let chunk = match chunk {
            Ok(c) => c,
            Err(e) => return WorkerExit::Error(e.into()),
        };
        for l in &ctx.limits {
            tokio::select! {
                _ = l.acquire(chunk.len() as u64) => {}
                _ = wc.cancelled() => return cancelled(),
            }
        }
        let limit = ctx.segs.lock().unwrap()[idx].end; // may have shrunk when stolen
        if pos <= limit {
            let take = (chunk.len() as u64).min((limit - pos).saturating_add(1)) as usize;
            if let Err(e) = ctx.file.write_at(pos, &chunk[..take]) {
                return WorkerExit::Error(e);
            }
            pos += take as u64;
        }
        let mut s = ctx.segs.lock().unwrap();
        let g = &mut s[idx];
        g.done = (pos - g.start).min(g.end - g.start + 1);
        if pos > g.end {
            g.active = false;
            return WorkerExit::Finished;
        }
    }
    // The stream ended early.
    let mut s = ctx.segs.lock().unwrap();
    let g = &mut s[idx];
    if g.end == UNKNOWN_END {
        g.end = pos.saturating_sub(1); // unknown length: end of stream means done
        g.done = pos - g.start;
        g.active = false;
        WorkerExit::Finished
    } else {
        WorkerExit::Error(BuddyError::Reset)
    }
}

type Workers = JoinSet<(usize, WorkerExit)>;

fn spawn_worker(
    set: &mut Workers,
    live: &mut HashMap<usize, CancellationToken>,
    ctx: &Arc<TaskCtx>,
    idx: usize,
    delay: Duration,
) {
    let tok = ctx.stop.child_token();
    live.insert(idx, tok.clone());
    let c = ctx.clone();
    set.spawn(async move {
        if !delay.is_zero() {
            tokio::select! { _ = tokio::time::sleep(delay) => {}, _ = tok.cancelled() => return (idx, WorkerExit::Cancelled) }
        }
        (idx, run_worker(c, idx, tok).await)
    });
}

/// Closes connections that stay below 25% of the average speed for 10 s (never the last one).
#[derive(Default)]
struct Watchdog {
    last: HashMap<usize, u64>,
    slow: HashMap<usize, u32>,
}

impl Watchdog {
    fn tick(&mut self, ctx: &TaskCtx, live: &HashMap<usize, CancellationToken>, min_split: u64) {
        let segs = ctx.segs.lock().unwrap();
        let rates: Vec<(usize, u64)> = live
            .keys()
            .map(|&i| {
                let d = segs[i].done;
                (i, d.saturating_sub(self.last.insert(i, d).unwrap_or(d)))
            })
            .collect();
        if rates.len() < 2 {
            self.slow.clear();
            return;
        }
        let avg = rates.iter().map(|r| r.1).sum::<u64>() as f64 / rates.len() as f64;
        for (i, d) in rates {
            if avg > 0.0 && (d as f64) < 0.25 * avg && segs[i].remaining() > min_split {
                let n = self.slow.entry(i).or_insert(0);
                *n += 1;
                if *n >= 10 {
                    self.slow.remove(&i);
                    self.last.remove(&i);
                    live[&i].cancel();
                }
            } else {
                self.slow.remove(&i);
            }
        }
    }
}

pub async fn run_download(
    job: Job,
    tx: UnboundedSender<TaskMsg>,
    cancel: CancellationToken,
) -> Outcome {
    let mut segments = job.segments.clone();
    let fail = |e: BuddyError, s: Vec<Segment>| Outcome::Failed(e, s);
    let log = |level: &str, m: String| job.store.log(job.id, level, m);

    // 1. Probe (also checks that a resumed download still matches the server's file).
    let pc = super::probe_client(&job.user_agent);
    let p = tokio::select! {
        r = probe(&pc, &job.url, &job.headers) => match r { Ok(p) => p, Err(e) => { log("error", format!("probe failed: {e}")); return fail(e, segments) } },
        _ = cancel.cancelled() => return Outcome::Paused(segments),
    };
    log(
        "info",
        format!(
            "probe: size={:?} ranges={} etag={:?}",
            p.size, p.ranges, p.etag
        ),
    );
    let changed = !segments.is_empty()
        && (p.size != job.size || (p.etag.is_some() && job.etag.is_some() && p.etag != job.etag));
    if changed || (!segments.is_empty() && !p.ranges) {
        if changed {
            let _ = tx.send(TaskMsg::Notice(
                job.id,
                "The file changed on the server, so the download restarted.".into(),
            ));
            log(
                "warn",
                "file changed on the server; restarting from the beginning".into(),
            );
        }
        segments.clear(); // can't resume: start over
    }

    // 2. Name, category, folder.
    let name = if job.file_name.is_empty() {
        naming::unique_path(&job.dir, &p.suggested_name)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    } else {
        job.file_name.clone()
    };
    let cat = category::category_for(&name, p.mime.as_deref());
    let dir = if job.category_folders && job.default_dir && job.file_name.is_empty() {
        job.dir.join(category::folder_name(cat))
    } else {
        job.dir.clone()
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return fail(e.into(), segments);
    }
    let part_path = dir.join(format!("{name}{}", naming::PART_SUFFIX));
    let can_range = p.ranges && p.size.is_some_and(|s| s > 0);

    // 3. Part file + plan.
    let have_part = !segments.is_empty()
        && part_path.exists()
        && (!can_range
            || PartFile::open_existing(&part_path)
                .map(|f| f.len() == p.size.unwrap())
                .unwrap_or(false));
    let file = if have_part {
        PartFile::open_existing(&part_path)
    } else {
        segments.clear();
        let needed = p.size.unwrap_or(0);
        if let Err(e) = diskspace::ensure_space(&dir, needed) {
            return fail(e, segments);
        }
        PartFile::create(&part_path, if can_range { p.size } else { None })
    };
    let file = match file {
        Ok(f) => f,
        Err(e) => return fail(e, segments),
    };
    if segments.is_empty() {
        segments = if can_range {
            segment::plan(p.size.unwrap(), job.connections, job.min_segment)
        } else if p.size == Some(0) {
            vec![]
        } else {
            vec![Segment {
                start: 0,
                end: p.size.map(|s| s - 1).unwrap_or(UNKNOWN_END),
                done: 0,
                active: true,
            }]
        };
    }
    for s in segments.iter_mut() {
        s.active = s.remaining() > 0;
    }
    let expected = job.checksum.clone().or(p.digest.clone());
    let _ = tx.send(TaskMsg::Info(
        job.id,
        Info {
            final_url: p.final_url.clone(),
            file_name: name.clone(),
            dir: dir.clone(),
            category: cat,
            mime: p.mime.clone(),
            size: p.size,
            ranges: can_range,
            etag: p.etag.clone(),
            last_modified: p.last_modified.clone(),
            segments: segments.clone(),
            checksum: expected.clone(),
        },
    ));

    let validator = p
        .etag
        .as_ref()
        .filter(|e| !e.starts_with("W/"))
        .cloned()
        .or(p.last_modified.clone());
    let ctx = Arc::new(TaskCtx {
        client: segment_client(&job.user_agent, job.connect_timeout_s, job.read_timeout_s),
        url: p.final_url.clone(),
        headers: job.headers.clone(),
        segs: Mutex::new(segments),
        file,
        stop: cancel.child_token(),
        ranges: can_range,
        validator,
        limits: [job.global_limit.clone(), job.item_limit.clone()],
        conns: AtomicU8::new(0),
    });
    let _ = tx.send(TaskMsg::Started(job.id, ctx.clone()));

    // 4. Workers (at most `connections` at once; the rest wait in `pending`).
    let mut set: Workers = JoinSet::new();
    let mut live = HashMap::new();
    let mut pending: VecDeque<usize> = ctx
        .segs
        .lock()
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, s)| s.active)
        .map(|(i, _)| i)
        .collect();
    for _ in 0..job.connections.max(1) {
        if let Some(i) = pending.pop_front() {
            spawn_worker(&mut set, &mut live, &ctx, i, Duration::ZERO);
        }
    }
    let mut first_err = None;
    let mut fails: HashMap<usize, (u32, u64)> = HashMap::new(); // idx -> (consecutive failures, done at last failure)
    let mut dog = Watchdog::default();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut ckpt = tokio::time::interval(Duration::from_secs(2));
    ckpt.tick().await;
    while !set.is_empty() {
        tokio::select! {
            Some(res) = set.join_next() => {
                let (idx, exit) = res.expect("worker panicked");
                live.remove(&idx);
                match exit {
                    WorkerExit::Finished => {
                        fails.remove(&idx);
                        if ctx.stop.is_cancelled() { continue; }
                        if let Some(n) = pending.pop_front() {
                            spawn_worker(&mut set, &mut live, &ctx, n, Duration::ZERO);
                        } else if can_range {
                            let new = segment::steal(&mut ctx.segs.lock().unwrap(), job.min_segment);
                            if let Some(n) = new { spawn_worker(&mut set, &mut live, &ctx, n, Duration::ZERO); }
                        }
                    }
                    WorkerExit::Replaced => spawn_worker(&mut set, &mut live, &ctx, idx, Duration::ZERO),
                    WorkerExit::Cancelled => {}
                    WorkerExit::FileChanged => { first_err.get_or_insert(BuddyError::FileChanged); ctx.stop.cancel(); }
                    WorkerExit::Error(e) => {
                        // A flaky connection gets 3 quick retries (1, 2, 4 s) before the whole download backs off.
                        let quick = matches!(classify(&e, true), ErrorClass::Network | ErrorClass::Transient | ErrorClass::Throttled { .. });
                        let done = ctx.segs.lock().unwrap()[idx].done;
                        let f = fails.entry(idx).or_insert((0, done));
                        if done > f.1 { f.0 = 0; }
                        *f = (f.0 + 1, done);
                        if quick && f.0 <= 3 && !ctx.stop.is_cancelled() {
                            log("warn", format!("connection {idx}: {e}; retrying in {} s", 1u64 << (f.0 - 1)));
                            spawn_worker(&mut set, &mut live, &ctx, idx, Duration::from_secs(1 << (f.0 - 1)));
                        } else {
                            log("error", format!("connection {idx}: {e}"));
                            first_err.get_or_insert(e);
                            ctx.stop.cancel();
                        }
                    }
                }
            }
            _ = tick.tick() => dog.tick(&ctx, &live, job.min_segment),
            _ = ckpt.tick() => {
                // Checkpoint rule: bytes reach the disk first, then the database hears about them.
                let segs = ctx.segs.lock().unwrap().clone();
                let c = ctx.clone();
                let _ = tokio::task::spawn_blocking(move || { let _ = c.file.sync(); }).await;
                job.store.checkpoint(job.id, segs);
            }
        }
    }

    // 5. Finish.
    let segs = ctx.segs.lock().unwrap().clone();
    let _ = ctx.file.sync();
    job.store.checkpoint(job.id, segs.clone());
    if let Some(e) = first_err {
        return fail(e, segs);
    }
    if cancel.is_cancelled() {
        return Outcome::Paused(segs);
    }
    if segs.iter().any(|s| s.remaining() > 0) {
        return fail(BuddyError::Reset, segs);
    }
    let total = if can_range {
        p.size.unwrap()
    } else {
        segs.iter().map(|s| s.done).sum()
    };
    if !can_range {
        if let Err(e) = ctx.file.set_len(total) {
            return fail(e, segs);
        }
    } else if ctx.file.len() != total {
        return fail(BuddyError::SizeMismatch, segs);
    }

    // 6. Verify: the size always, the checksum when we know one. A damaged file is never shown as Done.
    let mut checksum_actual = None;
    if let (true, Some(cs)) = (job.verify, expected) {
        let (path, t2, id) = (part_path.clone(), tx.clone(), job.id);
        let _ = tx.send(TaskMsg::Verifying(id, 0.0));
        let r = tokio::task::spawn_blocking(move || {
            verify::hash_file(&path, cs.algo, |p| {
                let _ = t2.send(TaskMsg::Verifying(id, p));
            })
            .map(|h| (h == cs.hex, h))
        })
        .await;
        match r {
            Ok(Ok((true, h))) => checksum_actual = Some(h),
            Ok(Ok((false, h))) => {
                log("error", format!("checksum mismatch: got {h}"));
                let _ = std::fs::remove_file(&part_path);
                return fail(BuddyError::Checksum, vec![]);
            }
            Ok(Err(e)) => return fail(e.into(), segs),
            Err(_) => return fail(BuddyError::Other("verification stopped".into()), segs),
        }
    }
    let mut dest = dir.join(&name);
    if dest.exists() {
        dest = naming::unique_path(&dir, &name);
    }
    if let Err(e) = ctx.file.finalize(&dest) {
        return fail(e, segs);
    }
    log("info", format!("completed: {}", dest.display()));
    Outcome::Completed {
        file_name: dest.file_name().unwrap().to_string_lossy().into_owned(),
        size: total,
        checksum_actual,
    }
}
