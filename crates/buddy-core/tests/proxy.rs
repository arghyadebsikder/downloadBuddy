//! The proxy setting: downloads go through the proxy that was typed in, and not when it is off.
//! Its own test file because the proxy is a process-wide setting.
use buddy_core::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering::SeqCst},
    Arc,
};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// A tiny HTTP proxy for plain http:// targets that counts the requests it carries.
async fn proxy(count: Arc<AtomicUsize>) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut c, _)) = l.accept().await else {
                return;
            };
            let count = count.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 16 * 1024];
                let mut n = 0;
                loop {
                    let Ok(k) = c.read(&mut buf[n..]).await else {
                        return;
                    };
                    if k == 0 {
                        return;
                    }
                    n += k;
                    if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let first = head.lines().next().unwrap_or("");
                let mut parts = first.split(' ');
                let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
                let Some(rest) = target.strip_prefix("http://") else {
                    return;
                };
                let (host, path) = rest
                    .split_once('/')
                    .map(|(h, p)| (h, format!("/{p}")))
                    .unwrap_or((rest, "/".into()));
                count.fetch_add(1, SeqCst);
                let Ok(mut up) = TcpStream::connect(host).await else {
                    return;
                };
                let rewritten = head.replacen(first, &format!("{method} {path} HTTP/1.1"), 1);
                let rewritten = rewritten.replace("\r\n\r\n", "\r\nConnection: close\r\n\r\n");
                let _ = up.write_all(rewritten.as_bytes()).await;
                let _ = tokio::io::copy_bidirectional(&mut c, &mut up).await;
            });
        }
    });
    port
}

async fn download(base: &str, dir: &std::path::Path, proxy_mode: &str, proxy_url: &str) -> bool {
    let (h, mut rx) = Engine::start(Config {
        download_dir: dir.into(),
        category_folders: false,
        retry_attempts: 1,
        proxy_mode: proxy_mode.into(),
        proxy_url: proxy_url.into(),
        ..Default::default()
    });
    let id = h
        .add(AddRequest {
            url: format!("{base}/file/300000?seed=1&disposition=p.bin"),
            start: true,
            ..Default::default()
        })
        .await;
    let Ok(id) = id else { return false };
    let r = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Ok(Event::State(v)) = rx.recv().await {
                if v.id == id && v.state == State::Completed {
                    return true;
                }
                if v.id == id && v.state == State::Failed {
                    return false;
                }
            }
        }
    })
    .await;
    r.unwrap_or(false)
}

#[tokio::test]
async fn downloads_use_the_proxy_that_was_typed_in() {
    let base = format!(
        "http://{}",
        test_server::serve(([127, 0, 0, 1], 0).into()).await
    );
    let count = Arc::new(AtomicUsize::new(0));
    let port = proxy(count.clone()).await;

    let d = tempfile::tempdir().unwrap();
    assert!(
        download(&base, d.path(), "manual", &format!("127.0.0.1:{port}")).await,
        "through the proxy"
    );
    assert!(count.load(SeqCst) > 0, "the proxy carried the requests");
    assert_eq!(
        std::fs::metadata(d.path().join("p.bin")).unwrap().len(),
        300_000
    );

    let before = count.load(SeqCst);
    let d2 = tempfile::tempdir().unwrap();
    assert!(download(&base, d2.path(), "none", "").await, "direct");
    assert_eq!(
        count.load(SeqCst),
        before,
        "no proxy: nothing goes through it"
    );

    // A proxy that is not there: the download fails instead of silently going around it.
    let d3 = tempfile::tempdir().unwrap();
    assert!(!download(&base, d3.path(), "manual", "127.0.0.1:1").await);
}

#[test]
fn proxy_addresses_are_understood() {
    use buddy_core::http::proxy_from;
    assert!(proxy_from("host:8080").is_some());
    assert!(proxy_from("http://user:pw@host:8080").is_some());
    assert!(proxy_from("socks5://127.0.0.1:1080").is_some());
    assert!(proxy_from("ftp://host").is_none());
    assert!(proxy_from("").is_none());
    assert!(proxy_from("not a url").is_none());
}
