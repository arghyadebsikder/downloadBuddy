//! Tiny command-line front end for the engine:
//! `buddy-cli get <url> [-c 8] [-o dir] [--data dir] [--sum hex] [--limit bytes/s]`
//! `buddy-cli video <url> [--list] [-q best|2160|1440|1080|720|480|360|240|144|mp3|m4a] [-o dir] [--data dir]`
//! With `--data` downloads are saved, so running the same command again continues where it stopped.
//! `video` takes a video page (YouTube and the other sites yt-dlp knows); it needs yt-dlp, FFmpeg
//! and Deno on the PATH or in `<data>/tools`.
use buddy_core::media::presets::Preset;
use buddy_core::media::resolver::{media_request, Resolution};
use buddy_core::media::ytdlp::{MediaSpec, Quality};
use buddy_core::*;
use std::{io::Write, path::PathBuf};
use tokio::sync::broadcast::{error::RecvError, Receiver};

fn size(n: u64) -> String {
    let (mut v, mut u) = (n as f64, 0);
    while v >= 1024.0 && u < 4 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", ["B", "KB", "MB", "GB", "TB"][u])
    }
}

const USAGE: &str = "usage:
  buddy-cli get <url> [-c connections] [-o dir] [--data dir] [--sum hex] [--limit bytes/s]
  buddy-cli video <url> [--list] [-q best|2160|1440|1080|720|480|360|240|144|mp3|m4a] [-o dir] [--data dir]";

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("get") if args.len() >= 2 => get(&args).await,
        Some("video") if args.len() >= 2 => video(&args).await,
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
}

async fn get(args: &[String]) {
    let url = args[1].clone();
    let (mut conns, mut dir) = (8u8, PathBuf::from("."));
    let (mut data, mut sum, mut limit) = (None, None, None);
    let mut it = args[2..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-c" => conns = it.next().and_then(|v| v.parse().ok()).unwrap_or(8),
            "-o" => dir = it.next().map(PathBuf::from).unwrap_or(dir),
            "--data" => data = it.next().map(PathBuf::from),
            "--sum" => sum = it.next().cloned(),
            "--limit" => limit = it.next().and_then(|v| v.parse::<u64>().ok()),
            _ => {}
        }
    }
    let cfg = Config {
        download_dir: dir.clone(),
        category_folders: false,
        data_dir: data,
        speed_limit: limit,
        ..Default::default()
    };
    let (h, rx) = Engine::start(cfg);
    // A saved download of the same link carries on by itself; otherwise add a new one.
    let existing = h.list().await.into_iter().find(|v| v.url == url);
    let id = match existing {
        Some(v) => {
            if v.state == State::Paused || v.state == State::Failed {
                let _ = h.resume(vec![v.id]);
            }
            v.id
        }
        None => match h
            .add(AddRequest {
                url,
                connections: Some(conns),
                start: true,
                dir: Some(dir),
                checksum: sum,
                ..Default::default()
            })
            .await
        {
            Ok(id) => id,
            Err(e) => return fail(e.message()),
        },
    };
    watch(&h, rx, id).await;
}

/// "720", "720p", "best", "mp3", "m4a" to a preset.
fn quality(word: &str) -> Option<Preset> {
    match word.to_ascii_lowercase().trim_end_matches('p') {
        "best" | "" => Some(Preset::Best),
        "mp3" | "audio" => Some(Preset::AudioMp3),
        "m4a" => Some(Preset::AudioM4a),
        n => Preset::from_step(n.parse().ok()?),
    }
}

/// The word that picks this line of the quality list with `-q`.
fn word(q: &Quality) -> String {
    match (q.preset, q.height) {
        (Preset::Best, _) => "best".into(),
        (Preset::AudioMp3, _) => "mp3".into(),
        (Preset::AudioM4a, _) => "m4a".into(),
        (_, Some(h)) => h.to_string(),
        _ => String::new(),
    }
}

fn duration(s: f64) -> String {
    let s = s as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

async fn video(args: &[String]) {
    let url = args[1].clone();
    let (mut dir, mut data, mut list) = (PathBuf::from("."), None, false);
    let mut want = Preset::Best;
    let mut it = args[2..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--list" => list = true,
            "-o" => dir = it.next().map(PathBuf::from).unwrap_or(dir),
            "--data" => data = it.next().map(PathBuf::from),
            "-q" => {
                let w = it.next().cloned().unwrap_or_default();
                match quality(&w) {
                    Some(p) => want = p,
                    None => return fail(format!("Don't know the quality \"{w}\".\n{USAGE}")),
                }
            }
            _ => {}
        }
    }
    let (h, rx) = Engine::start(Config {
        download_dir: dir.clone(),
        category_folders: false,
        data_dir: data,
        ..Default::default()
    });
    let m = match h.resolve(&url, &[], false).await {
        Ok(Resolution::Media(m)) => *m,
        Ok(Resolution::Playlist(p)) => {
            return fail(format!(
                "That link is a playlist of {} videos. Use the link of one video.",
                p.entries.len()
            ))
        }
        Ok(Resolution::Protected) => {
            return fail("This content is protected and can't be downloaded.".into())
        }
        Ok(Resolution::NeedsSignIn) => {
            return fail("This site wants you to be signed in. Use the app with your browser.".into())
        }
        Ok(Resolution::ToolsMissing { tool }) => {
            return fail(format!(
                "{tool} is needed for video sites. Put yt-dlp, ffmpeg and deno on the PATH, or in <data>/tools."
            ))
        }
        Ok(Resolution::Direct) | Ok(Resolution::Stream(_)) => {
            return fail("That link is a file or a stream, not a video page: use `buddy-cli get`.".into())
        }
        Ok(Resolution::Unsupported) => return fail("This page isn't supported.".into()),
        Err(e) => return fail(e.message()),
    };
    if list {
        println!(
            "{}{}",
            m.title,
            m.duration
                .map(|d| format!(" ({})", duration(d)))
                .unwrap_or_default()
        );
        for q in &m.qualities {
            println!(
                "  -q {:<5} {:<12} {}",
                word(q),
                match q.height {
                    Some(h) if q.preset == Preset::Best => format!("best, {h}p"),
                    Some(h) => format!("{h}p"),
                    None => "audio only".into(),
                },
                q.size
                    .map(|s| format!("about {}", size(s)))
                    .unwrap_or_default()
            );
        }
        h.shutdown().await;
        return;
    }
    let spec = MediaSpec {
        preset: want,
        title: Some(m.title.clone()),
        thumbnail: m.thumbnail.clone(),
        ..Default::default()
    };
    let id = match h
        .add(media_request(&m.url, spec, Some(dir), vec![], None))
        .await
    {
        Ok(id) => id,
        Err(e) => return fail(e.message()),
    };
    watch(&h, rx, id).await;
}

/// Prints progress until the download ends.
async fn watch(h: &EngineHandle, mut rx: Receiver<Event>, id: DownloadId) {
    let t = std::time::Instant::now();
    loop {
        match rx.recv().await {
            Ok(Event::Progress(p)) => {
                if let Some(p) = p.iter().find(|p| p.id == id) {
                    let total = h.list().await.first().and_then(|v| v.size);
                    let pct = total
                        .filter(|t| *t > 0)
                        .map(|t| format!("{}%", p.downloaded * 100 / t))
                        .unwrap_or_default();
                    print!(
                        "\r{pct:>4} {:>10} {:>10}/s {} conn   ",
                        size(p.downloaded),
                        size(p.speed),
                        p.connections_active
                    );
                    let _ = std::io::stdout().flush();
                }
            }
            Ok(Event::State(v)) if v.id == id => match v.state {
                State::Completed => return done(h, id, t).await,
                State::Failed | State::LinkExpired => {
                    return fail(v.error.map(|e| e.message).unwrap_or_default())
                }
                _ => {}
            },
            Err(RecvError::Closed) => return,
            _ => {}
        }
        // The download may already have been complete when we started.
        if t.elapsed().as_millis() < 700 {
            if let Some(v) = h.list().await.into_iter().find(|v| v.id == id) {
                if v.state == State::Completed {
                    return done(h, id, t).await;
                }
            }
        }
    }
}

async fn done(h: &EngineHandle, id: DownloadId, t: std::time::Instant) {
    let v = h.list().await.into_iter().find(|v| v.id == id).unwrap();
    let secs = t.elapsed().as_secs_f64().max(0.001);
    println!(
        "\nDone: {} ({}) in {secs:.1}s = {}/s",
        v.file_name,
        size(v.size.unwrap_or(0)),
        size((v.size.unwrap_or(0) as f64 / secs) as u64)
    );
    h.shutdown().await;
}

fn fail(m: String) {
    eprintln!("\nFailed: {m}");
    std::process::exit(1);
}
