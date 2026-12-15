//! The crash test: kill the downloader process again and again at random moments.
//! Every restart must continue by itself and the finished file must be byte-for-byte correct.
//! Slow (about 3 minutes), so it only runs with `cargo test -p buddy-cli -- --ignored`.
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const MIB: u64 = 1024 * 1024;

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn survives_fifty_hard_kills() {
    let cycles: usize = std::env::var("KILL_CYCLES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(50);
    let size = 2048 * MIB;
    let base = format!(
        "http://{}",
        test_server::serve(([127, 0, 0, 1], 0).into()).await
    );
    let url = format!("{base}/file/{size}?seed=77&throttle=2m"); // 8 connections x 2 MiB/s
    let (out, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let exe = env!("CARGO_BIN_EXE_buddy-cli");
    let run = |url: &str| {
        Command::new(exe)
            .args(["get", url, "-o"])
            .arg(out.path())
            .arg("--data")
            .arg(data.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };

    let mut finished_early = false;
    for i in 0..cycles {
        let mut child = run(&url);
        // Long enough for at least one 2 s checkpoint, short enough to cut mid-download.
        let ms = 2400 + fastrand::u64(0..700);
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(ms) {
            if child.try_wait().unwrap().is_some() {
                finished_early = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        if finished_early {
            eprintln!("download finished after {i} kills");
            break;
        }
        child.kill().unwrap(); // TerminateProcess / SIGKILL: no chance to clean up
        child.wait().unwrap();
    }

    // The last run is left alone and must finish by itself.
    let mut child = run(&url);
    let status = tokio::task::spawn_blocking(move || {
        let s = child.wait().unwrap();
        let mut err = String::new();
        child.stderr.take().unwrap().read_to_string(&mut err).ok();
        (s, err)
    })
    .await
    .unwrap();
    assert!(status.0.success(), "final run failed: {}", status.1);

    let files: Vec<_> = std::fs::read_dir(out.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(
        files.len(),
        1,
        "exactly one finished file and no leftovers: {files:?}"
    );
    let mut h = Sha256::new();
    std::io::copy(&mut std::fs::File::open(&files[0]).unwrap(), &mut h).unwrap();
    let got = format!("{:x}", h.finalize());

    let mut want = Sha256::new();
    let mut buf = vec![0u8; MIB as usize];
    let mut off = 0;
    while off < size {
        let n = (size - off).min(MIB) as usize;
        test_server::fill(77, 0, off, &mut buf[..n]);
        want.update(&buf[..n]);
        off += n as u64;
    }
    assert_eq!(
        got,
        format!("{:x}", want.finalize()),
        "file differs after {cycles} kills"
    );
}
