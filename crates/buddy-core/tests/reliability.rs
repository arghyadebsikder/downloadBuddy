//! v0.2 tests: the engine survives drops, throttling, offline periods, expired links,
//! changed files and bad checksums, and never reports a damaged file as complete.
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

fn sha_of(size: u64, seed: u64, version: u64) -> String {
    let mut h = Sha256::new();
    let mut buf = vec![0u8; MIB as usize];
    let mut off = 0;
    while off < size {
        let n = (size - off).min(MIB) as usize;
        test_server::fill(seed, version, off, &mut buf[..n]);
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

/// Waits for `pred` on a state event of `id`; returns every state seen on the way.
async fn until(
    rx: &mut Receiver<Event>,
    id: DownloadId,
    secs: u64,
    pred: impl Fn(&DownloadView) -> bool,
) -> (DownloadView, Vec<State>) {
    let end = Instant::now() + Duration::from_secs(secs);
    let mut seen = vec![];
    loop {
        match tokio::time::timeout(end.saturating_duration_since(Instant::now()), rx.recv()).await {
            Err(_) => panic!("timed out; states seen: {seen:?}"),
            Ok(Err(RecvError::Lagged(_))) => continue,
            Ok(Err(e)) => panic!("{e}"),
            Ok(Ok(Event::State(v))) if v.id == id => {
                seen.push(v.state);
                if pred(&v) {
                    return (v, seen);
                }
            }
            _ => {}
        }
    }
}

async fn completed(
    rx: &mut Receiver<Event>,
    id: DownloadId,
    secs: u64,
) -> (DownloadView, Vec<State>) {
    let (v, seen) = until(rx, id, secs, |v| {
        matches!(
            v.state,
            State::Completed | State::Failed | State::LinkExpired
        )
    })
    .await;
    assert_eq!(v.state, State::Completed, "{:?}", v.error);
    (v, seen)
}

#[tokio::test]
async fn survives_dropped_connections() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let size = 4 * MIB + 77;
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    let id = h
        .add(AddRequest {
            connections: Some(4),
            ..req(format!("{base}/file/{size}?seed=3&drop_after=300k"))
        })
        .await
        .unwrap();
    let (v, _) = completed(&mut rx, id, 40).await;
    assert_eq!(file_sha(&dir.path().join(&v.file_name)), sha_of(size, 3, 0));
}

#[tokio::test]
async fn retries_after_503_then_succeeds() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    let id = h
        .add(req(format!("{base}/file/500000?seed=4&status=503&times=3")))
        .await
        .unwrap();
    let (v, seen) = completed(&mut rx, id, 60).await;
    assert!(
        seen.contains(&State::Waiting),
        "should have waited between tries: {seen:?}"
    );
    assert_eq!(
        file_sha(&dir.path().join(&v.file_name)),
        sha_of(500000, 4, 0)
    );
}

#[tokio::test]
async fn honours_retry_after_on_429() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    let t = Instant::now();
    let id = h
        .add(req(format!(
            "{base}/file/100000?seed=4&status=429&times=1&retry_after=2"
        )))
        .await
        .unwrap();
    let (w, _) = until(&mut rx, id, 10, |v| v.state == State::Waiting).await;
    assert_eq!(w.wait_reason, Some(WaitReason::Retry));
    assert_eq!(w.error.as_ref().unwrap().code, "E_HTTP_429");
    completed(&mut rx, id, 30).await;
    assert!(
        t.elapsed() >= Duration::from_millis(1900),
        "must not retry before Retry-After"
    );
}

#[tokio::test]
async fn waits_for_network_and_continues() {
    // Pick a port, leave it closed (offline), then start the server there (back online).
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    let id = h
        .add(req(format!("http://127.0.0.1:{port}/file/300000?seed=6")))
        .await
        .unwrap();
    let (w, _) = until(&mut rx, id, 15, |v| v.state == State::Waiting).await;
    assert_eq!(w.wait_reason, Some(WaitReason::Network));
    test_server::serve(([127, 0, 0, 1], port).into()).await;
    let (v, _) = completed(&mut rx, id, 40).await; // the network monitor notices within ~5 s
    assert_eq!(
        file_sha(&dir.path().join(&v.file_name)),
        sha_of(300000, 6, 0)
    );
}

#[tokio::test]
async fn expired_link_can_be_refreshed() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let size = 6 * MIB;
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    // Streams drop every 300 KB; once the link is 1.5 s old every new request gets 403.
    let url = format!("{base}/file/{size}?seed=8&throttle=400k&drop_after=300k&expire_after=1.5s");
    let id = h
        .add(AddRequest {
            connections: Some(2),
            ..req(url)
        })
        .await
        .unwrap();
    let (v, _) = until(&mut rx, id, 30, |v| v.state == State::LinkExpired).await;
    assert!(v.downloaded > 0 && v.downloaded < size);
    assert!(v.error.unwrap().message.contains("Refresh"));

    // A link to a different file is refused…
    let other = h
        .refresh_link(
            id,
            &format!("{base}/file/{}?seed=8", size + 1),
            vec![],
            false,
        )
        .await
        .unwrap();
    assert!(
        matches!(other, RefreshOutcome::Mismatch { .. }),
        "{other:?}"
    );
    // …the same file under a new address is accepted and the download continues from where it was.
    let ok = h
        .refresh_link(
            id,
            &format!("{base}/file/{size}?seed=8&fresh=1"),
            vec![],
            false,
        )
        .await
        .unwrap();
    assert!(matches!(ok, RefreshOutcome::Accepted));
    let (v, _) = completed(&mut rx, id, 60).await;
    assert_eq!(file_sha(&dir.path().join(&v.file_name)), sha_of(size, 8, 0));
}

#[tokio::test]
async fn changed_file_restarts_cleanly() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let size = 3 * MIB;
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    // After 1 s the server serves a different version; reconnecting with If-Range gets a full 200.
    let id = h
        .add(AddRequest {
            connections: Some(2),
            ..req(format!(
                "{base}/file/{size}?seed=9&throttle=400k&drop_after=250k&change_after=1s"
            ))
        })
        .await
        .unwrap();
    let mut notice = false;
    let end = Instant::now() + Duration::from_secs(60);
    let v = loop {
        match tokio::time::timeout(end.saturating_duration_since(Instant::now()), rx.recv())
            .await
            .expect("timed out")
            .unwrap()
        {
            Event::Notice { id: i, .. } if i == id => notice = true,
            Event::State(v) if v.id == id && v.state == State::Completed => break v,
            Event::State(v) if v.id == id && v.state == State::Failed => panic!("{:?}", v.error),
            _ => {}
        }
    };
    assert!(notice, "the user should be told the file changed");
    // Whatever was saved must be one consistent version, never a mix.
    let got = file_sha(&dir.path().join(&v.file_name));
    assert_eq!(got, sha_of(size, 9, 1));
}

#[tokio::test]
async fn checksums_are_enforced() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let size = 2 * MIB;
    let (h, mut rx) = Engine::start(cfg(dir.path()));

    // user-supplied, right
    let good = sha_of(size, 11, 0);
    let id = h
        .add(AddRequest {
            checksum: Some(good.clone()),
            ..req(format!("{base}/file/{size}?seed=11"))
        })
        .await
        .unwrap();
    let (_, seen) = completed(&mut rx, id, 30).await;
    assert!(seen.contains(&State::Verifying));
    let d = h.details(id).await.unwrap();
    assert_eq!(d.checksum_actual.as_deref(), Some(good.as_str()));

    // user-supplied, wrong: never shown as complete, no final file left behind
    let id = h
        .add(AddRequest {
            checksum: Some("0".repeat(64)),
            connections: Some(2),
            ..req(format!("{base}/file/{size}?seed=12"))
        })
        .await
        .unwrap();
    let (v, _) = until(&mut rx, id, 30, |v| {
        matches!(v.state, State::Completed | State::Failed)
    })
    .await;
    assert_eq!(v.state, State::Failed);
    assert_eq!(v.error.unwrap().code, "E_CHECKSUM");
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        1,
        "only the first (good) file exists"
    );

    // the server's own Repr-Digest is checked automatically
    let id = h
        .add(req(format!("{base}/file/{size}?seed=13&digest=1")))
        .await
        .unwrap();
    let (v, _) = completed(&mut rx, id, 30).await;
    assert!(h.details(id).await.unwrap().checksum_actual.is_some());
    assert_eq!(
        file_sha(&dir.path().join(&v.file_name)),
        sha_of(size, 13, 0)
    );
    let id = h
        .add(req(format!("{base}/file/{size}?seed=14&digest=bad")))
        .await
        .unwrap();
    let (v, _) = until(&mut rx, id, 30, |v| {
        matches!(v.state, State::Completed | State::Failed)
    })
    .await;
    assert_eq!(v.error.unwrap().code, "E_CHECKSUM");

    // a malformed checksum is rejected up front
    assert!(h
        .add(AddRequest {
            checksum: Some("nothex".into()),
            ..req(format!("{base}/file/10"))
        })
        .await
        .is_err());
}

#[tokio::test]
async fn speed_limit_is_respected() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(Config {
        speed_limit: Some(2 * MIB),
        ..cfg(dir.path())
    });
    let t = Instant::now();
    let id = h
        .add(req(format!("{base}/file/{}?seed=15", 6 * MIB)))
        .await
        .unwrap();
    completed(&mut rx, id, 30).await;
    let secs = t.elapsed().as_secs_f64();
    assert!(
        (2.4..4.5).contains(&secs),
        "6 MiB at 2 MiB/s took {secs:.2}s"
    );
}

#[tokio::test]
async fn queue_can_be_reordered() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(Config {
        max_active: 1,
        ..cfg(dir.path())
    });
    let a = h
        .add(req(format!("{base}/file/2000000?seed=1&throttle=1m")))
        .await
        .unwrap();
    let b = h
        .add(req(format!("{base}/file/1000?seed=2")))
        .await
        .unwrap();
    let c = h
        .add(req(format!("{base}/file/1000?seed=3")))
        .await
        .unwrap();
    h.reorder(vec![c], Some(b)).unwrap();
    let mut order = vec![];
    let end = Instant::now() + Duration::from_secs(30);
    while order.len() < 3 {
        if let Event::State(v) =
            tokio::time::timeout(end.saturating_duration_since(Instant::now()), rx.recv())
                .await
                .expect("timed out")
                .unwrap()
        {
            if v.state == State::Completed {
                order.push(v.id);
            }
        }
    }
    assert_eq!(order, vec![a, c, b]);
}

#[tokio::test]
async fn pause_and_remove_do_not_leave_files() {
    let base = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(cfg(dir.path()));
    let id = h
        .add(req(format!(
            "{base}/file/{}?seed=16&throttle=500k",
            20 * MIB
        )))
        .await
        .unwrap();
    until(&mut rx, id, 10, |v| v.state == State::Downloading).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    h.remove(vec![id], true).unwrap();
    loop {
        if let Event::Removed { id: i } = rx.recv().await.unwrap() {
            if i == id {
                break;
            }
        }
    }
    // The files go once the task has flushed and stopped, which on a slow disk is well after
    // `Removed`.
    let left = || std::fs::read_dir(dir.path()).unwrap().count();
    let end = Instant::now() + Duration::from_secs(20);
    while left() > 0 && Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(left(), 0);
    assert!(h.list().await.is_empty());
}

#[tokio::test]
async fn a_schedule_starts_the_queue_and_says_when_it_is_done() {
    use buddy_core::schedule::{Action, FinishAction};
    let s = format!(
        "http://{}",
        test_server::serve(([127, 0, 0, 1], 0).into()).await
    );
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = Engine::start(Config {
        download_dir: dir.path().into(),
        category_folders: false,
        ..Default::default()
    });

    // With nothing to do, a start must not end in "shut down".
    h.run_schedule(Action::Start(FinishAction::Shutdown))
        .unwrap();
    let id = h
        .add(AddRequest {
            url: format!("{s}/file/200000?seed=3"),
            ..Default::default()
        })
        .await
        .unwrap();
    h.run_schedule(Action::Start(FinishAction::Sleep)).unwrap();

    let action = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            if let Ok(Event::QueueFinished { action }) = rx.recv().await {
                break action;
            }
        }
    })
    .await
    .expect("no QueueFinished");
    assert_eq!(action, FinishAction::Sleep);
    assert_eq!(
        h.list().await.iter().find(|v| v.id == id).unwrap().state,
        State::Completed
    );
}
