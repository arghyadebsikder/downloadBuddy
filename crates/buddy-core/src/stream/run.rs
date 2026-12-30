//! Downloads one stream: manifest -> segments in parallel -> one file.
use super::*;
use crate::http::naming;
use crate::http::task::Outcome;
use crate::media::ffmpeg;
use crate::types::DownloadId;
use futures_util::StreamExt;
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

/// What the manager shows while the job runs.
#[derive(Default)]
pub struct Progress {
    pub bytes: AtomicU64,
    /// Estimated final size (0 = unknown).
    pub est: AtomicU64,
    pub live: AtomicBool,
    pub stage: Mutex<Option<String>>,
    /// Set when a finished torrent goes on uploading.
    pub seed: Mutex<Option<crate::types::SeedStats>>,
}

impl Progress {
    pub fn set_stage(&self, s: Option<&str>) {
        *self.stage.lock().unwrap() = s.map(String::from);
    }
}

pub struct StreamJob {
    pub id: DownloadId,
    pub url: String,
    pub spec: StreamSpec,
    pub dir: PathBuf,
    pub file_name: String,
    pub connections: u8,
    pub headers: HeaderMap,
    pub user_agent: String,
    pub connect_timeout_s: u64,
    pub read_timeout_s: u64,
    pub ffmpeg: Option<PathBuf>,
    pub ffmpeg_env: Vec<(String, String)>,
    pub limits: Vec<Arc<Limiter>>,
    pub prog: Arc<Progress>,
    /// "Stop recording": ends a live recording and keeps what was saved.
    pub finish: CancellationToken,
}

enum Done {
    Completed { file_name: String, size: u64 },
    Paused,
}

pub async fn run_stream(job: StreamJob, cancel: CancellationToken) -> Outcome {
    match inner(&job, &cancel).await {
        Ok(Done::Completed { file_name, size }) => Outcome::Completed {
            file_name,
            size,
            checksum_actual: None,
        },
        Ok(Done::Paused) => Outcome::Paused(vec![]),
        Err(e) => Outcome::Failed(e, vec![]),
    }
}

pub fn work_dir(dir: &Path, file_name: &str) -> PathBuf {
    dir.join(format!("{file_name}.buddyparts"))
}

fn ext_of_name(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default()
}

/// Can the joined track be saved under this extension without converting it?
fn compatible(track_ext: &str, want: &str) -> bool {
    track_ext == want || (track_ext == "mp4" && matches!(want, "mp4" | "m4a" | "m4v" | "mov"))
}

pub(crate) fn container(ext: &str) -> &'static str {
    match ext {
        "mkv" => "matroska",
        "webm" => "webm",
        "mov" => "mov",
        "ts" => "mpegts",
        "mp3" => "mp3",
        "aac" => "adts",
        "flac" => "flac",
        _ => "mp4",
    }
}

async fn inner(job: &StreamJob, cancel: &CancellationToken) -> Result<Done> {
    let client = crate::http::with_proxy(reqwest::Client::builder())
        .user_agent(&job.user_agent)
        .connect_timeout(Duration::from_secs(job.connect_timeout_s))
        .read_timeout(Duration::from_secs(job.read_timeout_s))
        .build()
        .map_err(|e| BuddyError::Other(e.to_string()))?;
    let net = Net::new(client, job.headers.clone(), job.limits.clone());
    let url = crate::http::check_url(&job.url)?;
    job.prog.set_stage(Some("Reading the stream..."));
    let mut manifest = load_manifest(&net, &url).await?;
    let live = manifest.live;
    let r = manifest.pick(&job.spec)?;
    if live {
        let playlist = match r.video.as_ref().or(r.audio.as_ref()) {
            Some(Source::Playlist(u)) => u.clone(),
            _ => url.clone(),
        };
        return record(job, &net, &playlist, cancel).await;
    }
    let mut tracks: Vec<(&str, Track)> = vec![];
    for (label, src) in [("v", r.video), ("a", r.audio)] {
        match src {
            None => {}
            Some(Source::Track(t)) => tracks.push((label, t)),
            Some(Source::Playlist(u)) => {
                let (t, _, _, _) = hls::load_track(&net, &u).await?;
                tracks.push((label, t));
            }
        }
    }
    if tracks.is_empty() {
        return Err(BuddyError::Other(
            "This stream has nothing to download.".into(),
        ));
    }
    job.prog.set_stage(None);
    let work = work_dir(&job.dir, &job.file_name);
    tokio::fs::create_dir_all(&work).await?;
    // What has to be fetched, and what is already there from an earlier run.
    let mut items: Vec<(PathBuf, &Seg)> = vec![];
    for (label, t) in &tracks {
        if let Some(i) = &t.init {
            items.push((work.join(format!("{label}-init")), i));
        }
        for (n, s) in t.segs.iter().enumerate() {
            items.push((work.join(format!("{label}-{n:05}")), s));
        }
    }
    let total = items.len() as u64;
    let prog = &job.prog;
    prog.bytes.store(0, Relaxed);
    let (mut done_cnt, mut done_bytes) = (0u64, 0u64);
    let mut todo = vec![];
    for (p, s) in items.iter() {
        match tokio::fs::metadata(p).await {
            Ok(m) if m.len() > 0 => {
                done_cnt += 1;
                done_bytes += m.len();
            }
            _ => todo.push((p.clone(), *s)),
        }
    }
    prog.bytes.store(done_bytes, Relaxed);
    let update_est = |cnt: u64, bytes: u64| {
        if cnt > 0 {
            prog.est.store(bytes / cnt * total, Relaxed);
        }
    };
    update_est(done_cnt, done_bytes);
    let n = job.connections.clamp(1, 16) as usize;
    let mut running = futures_util::stream::FuturesUnordered::new();
    let mut queue = todo.into_iter();
    loop {
        while running.len() < n {
            let Some((p, s)) = queue.next() else { break };
            running.push(fetch_one(&net, s, p, prog));
        }
        if running.is_empty() {
            break;
        }
        tokio::select! {
            _ = cancel.cancelled() => return Ok(Done::Paused),
            Some(r) = running.next() => {
                let len = r?;
                done_cnt += 1;
                done_bytes += len;
                update_est(done_cnt, done_bytes);
            }
        }
    }
    prog.set_stage(Some("Joining the pieces..."));
    let out = assemble(job, &work, &tracks).await?;
    let _ = tokio::fs::remove_dir_all(&work).await;
    prog.set_stage(None);
    Ok(out)
}

async fn fetch_one(net: &Net, seg: &Seg, path: PathBuf, prog: &Progress) -> Result<u64> {
    let mut attempt = 0u32;
    loop {
        let counted = AtomicU64::new(0);
        let on = |n: u64| {
            counted.fetch_add(n, Relaxed);
            prog.bytes.fetch_add(n, Relaxed);
        };
        match net.get_seg(seg, &on).await {
            Ok(body) => {
                let len = body.len() as u64;
                let p = path.clone();
                tokio::task::spawn_blocking(move || -> std::io::Result<()> {
                    use std::io::Write;
                    let tmp = p.with_extension("tmp");
                    let mut f = std::fs::File::create(&tmp)?;
                    f.write_all(&body)?;
                    f.sync_all()?;
                    std::fs::rename(&tmp, &p)
                })
                .await
                .map_err(|e| BuddyError::Io(e.to_string()))??;
                return Ok(len);
            }
            Err(e) => {
                prog.bytes.fetch_sub(counted.load(Relaxed), Relaxed);
                attempt += 1;
                if attempt >= 4 || !e.is_retryable() {
                    return Err(e);
                }
                tokio::time::sleep(Duration::from_millis(300 << attempt)).await;
            }
        }
    }
}

fn concat_files(parts: Vec<PathBuf>, out: PathBuf) -> std::io::Result<u64> {
    use std::io::Write;
    let mut w = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&out)?);
    let mut total = 0;
    for p in parts {
        total += std::io::copy(&mut std::fs::File::open(p)?, &mut w)?;
    }
    w.flush()?;
    w.get_ref().sync_all()?;
    Ok(total)
}

fn track_files(work: &Path, label: &str, t: &Track) -> Vec<PathBuf> {
    let mut v = vec![];
    if t.init.is_some() {
        v.push(work.join(format!("{label}-init")));
    }
    v.extend((0..t.segs.len()).map(|n| work.join(format!("{label}-{n:05}"))));
    v
}

/// Joins the downloaded pieces and moves the result to its final name.
async fn assemble(job: &StreamJob, work: &Path, tracks: &[(&str, Track)]) -> Result<Done> {
    let want = ext_of_name(&job.file_name);
    let part = job
        .dir
        .join(format!("{}{}", job.file_name, naming::PART_SUFFIX));
    let mut name = job.file_name.clone();
    if tracks.len() == 1 && compatible(&tracks[0].1.ext, &want) {
        let (label, t) = &tracks[0];
        let (files, out) = (track_files(work, label, t), part.clone());
        tokio::task::spawn_blocking(move || concat_files(files, out))
            .await
            .map_err(|e| BuddyError::Io(e.to_string()))??;
    } else {
        // Each track becomes one file with its real extension, then ffmpeg joins or converts them.
        let mut joined = vec![];
        for (label, t) in tracks {
            let out = work.join(format!("{label}.{}", t.ext));
            let (files, o) = (track_files(work, label, t), out.clone());
            tokio::task::spawn_blocking(move || concat_files(files, o))
                .await
                .map_err(|e| BuddyError::Io(e.to_string()))??;
            joined.push(out);
        }
        match &job.ffmpeg {
            Some(ff) => {
                job.prog.set_stage(Some("Merging video and audio..."));
                ffmpeg::mux(
                    ff,
                    &job.ffmpeg_env,
                    &joined,
                    &part,
                    container(&want),
                    &["-c", "copy"],
                )
                .await?;
            }
            None if tracks.len() == 1 => {
                // No ffmpeg: keep the stream's own format instead of failing.
                let ext = &tracks[0].1.ext;
                name = format!(
                    "{}.{ext}",
                    job.file_name.rsplit_once('.').map_or(&*job.file_name, |(a, _)| a)
                );
                tokio::fs::rename(&joined[0], &part).await?;
            }
            None => {
                return Err(BuddyError::Coded(
                    "E_TOOLS_MISSING".into(),
                    "Joining video and audio needs FFmpeg. Install it from the setup dialog, then resume.".into(),
                ))
            }
        }
    }
    finish_file(job, &part, name).await
}

async fn finish_file(job: &StreamJob, part: &Path, name: String) -> Result<Done> {
    let (file_name, size) = place(&job.dir, part, &name).await?;
    Ok(Done::Completed { file_name, size })
}

/// Gives a finished file its name in `dir` (or the next free one): the name used and the size.
pub(crate) async fn place(dir: &Path, part: &Path, name: &str) -> Result<(String, u64)> {
    // Not unique_path straight away: it would count our own part file as taking the name.
    let mut final_path = dir.join(name);
    if final_path.exists() {
        final_path = naming::unique_path(dir, name);
    }
    let file_name = final_path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    tokio::fs::rename(part, &final_path).await?;
    let size = tokio::fs::metadata(&final_path).await?.len();
    Ok((file_name, size))
}

/// Records a live HLS stream until the user stops it (pause and "stop recording" both keep the file).
async fn record(
    job: &StreamJob,
    net: &Net,
    playlist: &Url,
    cancel: &CancellationToken,
) -> Result<Done> {
    use tokio::io::AsyncWriteExt;
    job.prog.live.store(true, Relaxed);
    job.prog.set_stage(Some("Recording live"));
    let part = job
        .dir
        .join(format!("{}{}", job.file_name, naming::PART_SUFFIX));
    let mut out = tokio::fs::File::create(&part).await?;
    let mut next_seq: Option<u64> = None;
    let mut ext = String::from("ts");
    let mut wrote_init = false;
    let mut written = 0u64;
    let mut failures = 0;
    'outer: loop {
        let (track, seq0, target, _) = match hls::load_track(net, playlist).await {
            Ok(x) => {
                failures = 0;
                x
            }
            Err(e) => {
                failures += 1;
                if failures > 5 && written == 0 {
                    return Err(e);
                }
                if failures > 20 {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
        };
        ext = track.ext.clone();
        if !wrote_init {
            if let Some(i) = &track.init {
                let b = net.get_seg(i, &|_| {}).await?;
                out.write_all(&b).await?;
                written += b.len() as u64;
            }
            wrote_init = true;
        }
        let first = next_seq.unwrap_or(seq0);
        for (i, s) in track.segs.iter().enumerate() {
            let seq = seq0 + i as u64;
            if seq < first {
                continue;
            }
            let count = |n: u64| {
                job.prog.bytes.fetch_add(n, Relaxed);
            };
            let b = tokio::select! {
                r = net.get_seg(s, &count) => match r {
                    Ok(b) => b,
                    Err(_) => { next_seq = Some(seq + 1); continue } // a lost piece: carry on
                },
                _ = cancel.cancelled() => break 'outer,
                _ = job.finish.cancelled() => break 'outer,
            };
            out.write_all(&b).await?;
            written += b.len() as u64;
            next_seq = Some(seq + 1);
        }
        if track.ended {
            break;
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs_f64((target / 2.0).clamp(0.4, 3.0))) => {}
            _ = cancel.cancelled() => break,
            _ = job.finish.cancelled() => break,
        }
    }
    out.flush().await?;
    out.sync_all().await?;
    drop(out);
    job.prog.live.store(false, Relaxed);
    if written == 0 {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(BuddyError::Other("Nothing was recorded.".into()));
    }
    let want = ext_of_name(&job.file_name);
    let mut name = job.file_name.clone();
    if !compatible(&ext, &want) {
        match &job.ffmpeg {
            Some(ff) => {
                job.prog.set_stage(Some("Converting..."));
                let src = job.dir.join(format!("{}.rec.{ext}", job.file_name));
                tokio::fs::rename(&part, &src).await?;
                let inputs = std::slice::from_ref(&src);
                let copy = &["-c", "copy"];
                let r =
                    ffmpeg::mux(ff, &job.ffmpeg_env, inputs, &part, container(&want), copy).await;
                let _ = tokio::fs::remove_file(&src).await;
                r?;
            }
            None => {
                name = format!(
                    "{}.{ext}",
                    job.file_name
                        .rsplit_once('.')
                        .map_or(&*job.file_name, |(a, _)| a)
                );
            }
        }
    }
    job.prog.set_stage(None);
    finish_file(job, &part, name).await
}
