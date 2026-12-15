//! Tiny command-line front end for the engine:
//! `buddy-cli get <url> [-c 8] [-o dir] [--data dir] [--sum hex] [--limit bytes/s]`
//! With `--data` downloads are saved, so running the same command again continues where it stopped.
use buddy_core::*;
use std::{io::Write, path::PathBuf};
use tokio::sync::broadcast::error::RecvError;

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

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("get") || args.len() < 2 {
        eprintln!("usage: buddy-cli get <url> [-c connections] [-o dir] [--data dir] [--sum hex] [--limit bytes/s]");
        std::process::exit(2);
    }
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
        data_dir: data,
        speed_limit: limit,
        ..Default::default()
    };
    let (h, mut rx) = Engine::start(cfg);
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
                State::Completed => return done(&h, id, t).await,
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
                    return done(&h, id, t).await;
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
