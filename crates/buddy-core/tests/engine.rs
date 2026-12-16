use buddy_core::*;
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use tokio::sync::broadcast::{error::RecvError, Receiver};

const MIB: u64 = 1024 * 1024;

async fn server() -> String {
    format!(
        "http://{}",
        test_server::serve(([127, 0, 0, 1], 0).into()).await
    )
}

fn expected_sha(size: u64, seed: u64) -> String {
    let mut h = Sha256::new();
    let mut buf = vec![0u8; MIB as usize];
    let mut off = 0;
    while off < size {
        let n = (size - off).min(MIB) as usize;
        test_server::fill(seed, 0, off, &mut buf[..n]);
        h.update(&buf[..n]);
        off += n as u64;
    }
    format!("{:x}", h.finalize())
}

fn file_sha(p: &Path) -> String {
    let mut h = Sha256::new();
    std::io::copy(&mut std::fs::File::open(p).unwrap(), &mut h).unwrap();
    format!("{:x}", h.finalize())
}

fn cfg(dir: &Path) -> Config {
    Config {
        download_dir: dir.into(),
        category_folders: false,
        min_segment: 256 * 1024,
        ..Default::default()
    }
}

fn req(url: String) -> AddRequest {
    AddRequest {
        url,
        start: true,
        ..Default::default()
    }
}

async fn wait(
    rx: &mut Receiver<Event>,
    id: DownloadId,
    want: State,
    secs: u64,
) -> Option<ErrorInfo> {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        match tokio::time::timeout(end.saturating_duration_since(Instant::now()), rx.recv()).await {
            Err(_) => panic!("timed out waiting for {want:?}"),
            Ok(Err(RecvError::Lagged(_))) => continue,
            Ok(Err(e)) => panic!("{e}"),
            Ok(Ok(Event::State(v)))
                if v.id == id && (v.state == want || v.state == State::Failed) =>
            {
                assert_eq!(v.state, want, "failed: {:?}", v.error);
                return v.error;
            }
            _ => {}
        }
    }
}

async fn run_one(url: String, conns: u8, dir: &Path) -> (DownloadView, f64) {
    let (h, mut rx) = Engine::start(cfg(dir));
    let t = Instant::now();
    let id = h
        .add(AddRequest {
            connections: Some(conns),
            ..req(url)
        })
        .await
        .unwrap();
    wait(&mut rx, id, State::Completed, 60).await;
    let secs = t.elapsed().as_secs_f64();
    (h.list().await.remove(0), secs)
}

#[tokio::test]
async fn small_and_large_files_match_sha256() {
    let base = server().await;
    for (size, seed) in [(1024u64, 1u64), (0, 1), (1, 2), (20 * MIB + 12345, 3)] {
        let dir = tempfile::tempdir().unwrap();
        let (v, _) = run_one(format!("{base}/file/{size}?seed={seed}"), 8, dir.path()).await;
        assert_eq!(v.size, Some(size));
        assert_eq!(
            file_sha(&dir.path().join(&v.file_name)),
            expected_sha(size, seed),
            "size {size}"
        );
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            1,
            "no leftover part file"
        );
    }
}

#[tokio::test]
async fn server_without_ranges_uses_one_connection() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (v, _) = run_one(
        format!("{base}/file/3000000?seed=5&noranges=1"),
        8,
        dir.path(),
    )
    .await;
    assert!(!v.resumable);
    assert_eq!(
        file_sha(&dir.path().join(&v.file_name)),
        expected_sha(3_000_000, 5)
    );
}

#[tokio::test]
async fn unknown_length() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (v, _) = run_one(
        format!("{base}/file/2500000?seed=6&noranges=1&no_length=1"),
        8,
        dir.path(),
    )
    .await;
    assert_eq!(v.size, Some(2_500_000));
    assert_eq!(
        file_sha(&dir.path().join(&v.file_name)),
        expected_sha(2_500_000, 6)
    );
}

#[tokio::test]
async fn redirects_and_disposition_name() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (v, _) = run_one(
        format!("{base}/redirect/5/file/500000?seed=7&disposition=report%20final.pdf"),
        4,
        dir.path(),
    )
    .await;
    assert_eq!(v.file_name, "report final.pdf");
    assert_eq!(
        file_sha(&dir.path().join("report final.pdf")),
        expected_sha(500_000, 7)
    );
}

#[tokio::test]
async fn eight_connections_beat_one_when_throttled() {
    let base = server().await;
    let url = format!("{base}/file/{}?seed=8&throttle=1m", 8 * MIB);
    let (d1, d8) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (_, t1) = run_one(url.clone(), 1, d1.path()).await;
    let (v, t8) = run_one(url, 8, d8.path()).await;
    println!(
        "1 connection: {t1:.1}s, 8 connections: {t8:.1}s, speed-up {:.1}x",
        t1 / t8
    );
    assert!(t1 / t8 >= 6.0, "speed-up only {:.1}x", t1 / t8);
    assert_eq!(
        file_sha(&d8.path().join(&v.file_name)),
        expected_sha(8 * MIB, 8)
    );
}

#[tokio::test]
async fn pause_and_resume_gives_identical_file() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    let size = 16 * MIB;
    let id = h
        .add(AddRequest {
            connections: Some(4),
            ..req(format!("{base}/file/{size}?seed=9&throttle=2m"))
        })
        .await
        .unwrap();
    wait(&mut rx, id, State::Downloading, 10).await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    h.pause(vec![id]).unwrap();
    wait(&mut rx, id, State::Paused, 10).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let v = h.list().await.remove(0);
    assert!(
        v.downloaded > 0 && v.downloaded < size,
        "downloaded {}",
        v.downloaded
    );
    h.resume(vec![id]).unwrap();
    wait(&mut rx, id, State::Completed, 60).await;
    let v = h.list().await.remove(0);
    assert_eq!(
        file_sha(&dir.path().join(&v.file_name)),
        expected_sha(size, 9)
    );
}

#[tokio::test]
async fn resumes_after_clean_restart() {
    let base = server().await;
    let (dir, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mk = || Config {
        data_dir: Some(data.path().into()),
        ..cfg(dir.path())
    };
    let size = 16 * MIB;
    let (h, mut rx) = Engine::start(mk());
    let id = h
        .add(AddRequest {
            connections: Some(4),
            ..req(format!("{base}/file/{size}?seed=10&throttle=1m"))
        })
        .await
        .unwrap();
    wait(&mut rx, id, State::Downloading, 10).await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    h.shutdown().await;

    let (h2, mut rx2) = Engine::start(mk());
    let v = h2.list().await.remove(0);
    // v0.2: interrupted downloads continue on their own
    assert!(
        matches!(v.state, State::Queued | State::Probing | State::Downloading),
        "{:?} {}/{:?} err={:?}",
        v.state,
        v.downloaded,
        v.size,
        v.error
    );
    assert!(v.downloaded > 0 && v.downloaded < size);
    wait(&mut rx2, id, State::Completed, 60).await;
    let v = h2.list().await.remove(0);
    assert_eq!(
        file_sha(&dir.path().join(&v.file_name)),
        expected_sha(size, 10)
    );
}

#[tokio::test]
async fn failures_and_queue() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(Config {
        max_active: 1,
        ..cfg(dir.path())
    });
    let bad = h
        .add(req(format!("{base}/file/10?status=404")))
        .await
        .unwrap();
    let e = wait_failed(&mut rx, bad).await;
    assert_eq!(e.code, "E_HTTP_404");
    assert!(h.add(req("ftp://x/y".into())).await.is_err());
    // with max_active = 1 the second download waits its turn but both finish
    let a = h
        .add(req(format!("{base}/file/8000000?seed=1&throttle=500k")))
        .await
        .unwrap();
    let b = h
        .add(req(format!("{base}/file/1000?seed=2")))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let l = h.list().await;
    assert_eq!(l.iter().find(|v| v.id == b).unwrap().state, State::Queued);
    wait(&mut rx, a, State::Completed, 30).await;
    wait(&mut rx, b, State::Completed, 30).await;
}

async fn wait_failed(rx: &mut Receiver<Event>, id: DownloadId) -> ErrorInfo {
    loop {
        if let Ok(Event::State(v)) = rx.recv().await {
            if v.id == id && v.state == State::Failed {
                return v.error.unwrap();
            }
        }
    }
}

/// Downloads land in Video / Compressed / Programs... inside the download folder, whether the
/// name came from the server or from the Add dialog (which always sends a name and the folder).
#[tokio::test]
async fn downloads_are_sorted_into_type_folders_by_default() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(Config {
        download_dir: dir.path().into(),
        min_segment: 256 * 1024,
        ..Default::default()
    });
    assert!(Config::default().category_folders);
    // 1. Name from the server (Content-Disposition), no folder given.
    let a = h
        .add(req(format!(
            "{base}/file/100000?seed=1&disposition=pack.zip"
        )))
        .await
        .unwrap();
    // 2. Name and the default folder both given, as the Add dialog does.
    let b = h
        .add(AddRequest {
            dir: Some(dir.path().into()),
            file_name: Some("setup.exe".into()),
            ..req(format!("{base}/file/100000?seed=2"))
        })
        .await
        .unwrap();
    // 3. A folder picked by hand is used exactly as it is.
    let own = dir.path().join("mine");
    let c = h
        .add(AddRequest {
            dir: Some(own.clone()),
            file_name: Some("notes.pdf".into()),
            ..req(format!("{base}/file/100000?seed=3"))
        })
        .await
        .unwrap();
    for id in [a, b, c] {
        wait(&mut rx, id, State::Completed, 30).await;
    }
    assert!(dir.path().join("Compressed/pack.zip").is_file());
    assert!(dir.path().join("Programs/setup.exe").is_file());
    assert!(own.join("notes.pdf").is_file());
    assert!(!dir.path().join("Documents").exists());
    // A second file of the same type goes into the folder that is already there.
    let d = h
        .add(AddRequest {
            file_name: Some("other.zip".into()),
            ..req(format!("{base}/file/50000?seed=4"))
        })
        .await
        .unwrap();
    wait(&mut rx, d, State::Completed, 30).await;
    assert!(dir.path().join("Compressed/other.zip").is_file());
    assert!(dir.path().join("Compressed/pack.zip").is_file());
}
