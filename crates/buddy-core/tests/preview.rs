//! `EngineHandle::preview` against the local test server: no internet.
use buddy_core::media::preview::Preview;
use buddy_core::*;
use std::time::{Duration, Instant};

async fn server() -> String {
    format!(
        "http://{}",
        test_server::serve(([127, 0, 0, 1], 0).into()).await
    )
}

fn headers() -> Vec<(String, String)> {
    vec![
        ("User-Agent".into(), "Browser/1".into()),
        ("Cookie".into(), "a=1".into()),
    ]
}

#[tokio::test]
async fn reads_the_pages_tags_with_the_headers_given() {
    let base = server().await;
    let (h, _rx) = Engine::start(Config::default());
    let want = Preview {
        title: Some("Clip & Browser/1 a=1".into()),
        uploader: None,
        thumbnail: Some("https://img.invalid/t.jpg".into()),
    };
    for page in ["og", "og-moved"] {
        let got = h.preview(&format!("{base}/{page}"), &headers()).await;
        assert_eq!(got.unwrap(), want, "{page}");
    }
    // With none given, the engine's own User-Agent.
    let got = h.preview(&format!("{base}/og"), &[]).await.unwrap();
    assert!(got.title.unwrap().starts_with("Clip & DownloadBuddy/"));
}

#[tokio::test]
async fn nothing_to_show_is_not_an_error_but_a_network_failure_is() {
    let base = server().await;
    let (h, _rx) = Engine::start(Config::default());
    // No title, not a page, gone, and a redirect to another host (which isn't followed).
    for path in ["/page", "/file/1000", "/file/1000?status=404", "/og-away"] {
        let got = h.preview(&format!("{base}{path}"), &headers()).await;
        assert_eq!(got.unwrap(), Preview::default(), "{path}");
    }
    assert!(h.preview("http://127.0.0.1:1/og", &[]).await.is_err());
    assert!(h.preview("file:///etc/passwd", &[]).await.is_err());
}

#[tokio::test]
async fn gives_up_after_a_few_seconds() {
    let base = server().await;
    let (h, _rx) = Engine::start(Config::default());
    let start = Instant::now();
    let got = h.preview(&format!("{base}/og-slow"), &[]).await;
    assert_eq!(got.unwrap_err(), BuddyError::Timeout);
    assert!(start.elapsed() < Duration::from_secs(7));
}
