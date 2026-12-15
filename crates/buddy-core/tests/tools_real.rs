//! Downloads the real helper tools from their publishers. Skipped unless asked for:
//!   BUDDY_TOOLS_DATA=<folder> cargo test -p buddy-core --test tools_real -- --ignored --nocapture
use buddy_core::media::tools;
use std::sync::atomic::{AtomicU64, Ordering};

#[tokio::test]
#[ignore = "downloads about 275 MB from the internet"]
async fn installs_the_real_tools() {
    let dir =
        std::path::PathBuf::from(std::env::var("BUDDY_TOOLS_DATA").expect("BUDDY_TOOLS_DATA"));
    for t in tools::ALL {
        if tools::tools_dir(&dir).join("state.json").is_file()
            && tools::status(Some(&dir))
                .await
                .iter()
                .any(|s| s.tool == t && s.managed)
        {
            println!("{}: already installed", t.name());
            continue;
        }
        let bytes = AtomicU64::new(0);
        let path = tools::install(t, &dir, &|done, _| bytes.store(done, Ordering::Relaxed))
            .await
            .unwrap();
        println!(
            "{}: {} bytes, checksum ok -> {}",
            t.name(),
            bytes.load(Ordering::Relaxed),
            path.display()
        );
    }
    for s in tools::status(Some(&dir)).await {
        println!(
            "{}: managed={} version={:?}",
            s.tool.name(),
            s.managed,
            s.version
        );
        assert!(s.managed && s.version.is_some());
    }
}
