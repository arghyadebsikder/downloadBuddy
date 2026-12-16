//! Torrents through the engine, between two sessions on this computer (no trackers, no DHT).
use buddy_core::torrent::{request, Source};
use buddy_core::*;
use librqbit::{
    AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerOptions, Session, SessionOptions,
};
use std::{net::SocketAddr, path::Path, time::Duration};
use tokio::sync::broadcast::Receiver;

fn bytes(seed: u8, n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

/// A session that serves `dir/stuff`, plus the .torrent data and its address.
async fn seeder(dir: &Path) -> (std::sync::Arc<Session>, Vec<u8>, SocketAddr) {
    std::fs::create_dir_all(dir.join("stuff")).unwrap();
    std::fs::write(dir.join("stuff/one.bin"), bytes(1, 700_000)).unwrap();
    std::fs::write(dir.join("stuff/two.bin"), bytes(2, 300_000)).unwrap();
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(2);
    let t = librqbit::create_torrent(
        &dir.join("stuff"),
        CreateTorrentOptions {
            piece_length: Some(32768),
            ..Default::default()
        },
        &spawner,
    )
    .await
    .unwrap();
    let data = t.as_bytes().unwrap().to_vec();
    let session = Session::new_with_opts(
        dir.into(),
        SessionOptions {
            dht: None,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions {
                listen_addr: "127.0.0.1:0".parse().unwrap(),
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let h = session
        .add_torrent(
            AddTorrent::from_bytes(data.clone()),
            Some(AddTorrentOptions {
                overwrite: true,
                output_folder: Some(dir.join("stuff").to_string_lossy().into_owned()),
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    h.wait_until_completed().await.unwrap();
    let addr = SocketAddr::from(([127, 0, 0, 1], session.listen_addr().unwrap().port()));
    (session, data, addr)
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_the_picked_files_and_removes_them_on_request() {
    let (seed_dir, dl, data) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let (_session, torrent, addr) = seeder(seed_dir.path()).await;
    let cfg = Config {
        download_dir: dl.path().into(),
        category_folders: false,
        data_dir: Some(data.path().into()),
        torrent_dht: false,
        torrent_ratio: 0.0,
        ..Default::default()
    };
    let (h, mut rx) = Engine::start(cfg);

    let info = h
        .torrent_info(Source {
            magnet: None,
            bytes: Some(torrent),
            peers: vec![addr],
        })
        .await
        .unwrap();
    assert_eq!(info.name, "stuff");
    assert_eq!(info.total, 1_000_000);
    let one = info
        .files
        .iter()
        .find(|f| f.path.ends_with("one.bin"))
        .unwrap()
        .index;

    let id = h
        .add(request(&info, Some(vec![one]), vec![addr], None, None))
        .await
        .unwrap();
    let v = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Ok(Event::State(v)) = rx.recv().await {
                if v.id == id && matches!(v.state, State::Completed | State::Failed) {
                    break v;
                }
            }
        }
    })
    .await
    .expect("torrent timed out");
    assert_eq!(v.state, State::Completed, "{:?}", v.error);
    assert_eq!(v.size, Some(700_000));
    let got = dl.path().join(&v.file_name);
    assert_eq!(
        std::fs::read(got.join("one.bin")).unwrap(),
        bytes(1, 700_000)
    );
    // The piece that straddles both files is fetched whole, so a bit of two.bin may be written. Its
    // order in the torrent follows the folder listing, which differs between systems: written at the
    // end, that bit makes the file look full length. So compare what is in it, not its size.
    let two = std::fs::read(got.join("two.bin")).unwrap_or_default();
    assert_ne!(
        two,
        bytes(2, 300_000),
        "the file that wasn't picked was downloaded"
    );

    h.remove(vec![id], true).unwrap();
    let _ = h.list().await;
    assert!(
        !got.exists(),
        "removing with its files deletes the torrent's folder"
    );
}

async fn state_of(rx: &mut Receiver<Event>, id: DownloadId, want: State) -> DownloadView {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Ok(Event::State(v)) = rx.recv().await {
                if v.id == id && (v.state == want || v.state == State::Failed) {
                    assert_eq!(v.state, want, "{:?}", v.error);
                    break v;
                }
            }
        }
    })
    .await
    .expect("timed out")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_torrent_seeds_until_stopped_or_removed() {
    let (seed_dir, dl, data) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let (_session, torrent, addr) = seeder(seed_dir.path()).await;
    let cfg = Config {
        download_dir: dl.path().into(),
        category_folders: false,
        data_dir: Some(data.path().into()),
        torrent_dht: false,
        torrent_ratio: 10.0,
        torrent_seed_minutes: 0,
        max_active: 1,
        ..Default::default()
    };
    let (h, mut rx) = Engine::start(cfg);
    let list = || Source {
        magnet: None,
        bytes: Some(torrent.clone()),
        peers: vec![addr],
    };
    let info = h.torrent_info(list()).await.unwrap();
    let add = || request(&info, None, vec![addr], None, None);

    let id = h.add(add()).await.unwrap();
    let v = state_of(&mut rx, id, State::Completed).await;
    assert!(v.seeding.is_some());
    // Progress events carry the upload figures.
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(Event::Progress(items)) = rx.recv().await {
                if items.iter().any(|p| p.id == id && p.seeding.is_some()) {
                    break;
                }
            }
        }
    })
    .await
    .expect("no seeding progress");

    // Seeding doesn't use up a download slot.
    let base = format!(
        "http://{}",
        test_server::serve(([127, 0, 0, 1], 0).into()).await
    );
    let other = h
        .add(AddRequest {
            url: format!("{base}/file/1000"),
            start: true,
            ..Default::default()
        })
        .await
        .unwrap();
    state_of(&mut rx, other, State::Completed).await;

    h.stop_seeding(vec![id]).unwrap();
    let v = state_of(&mut rx, id, State::Completed).await;
    assert!(v.seeding.is_none());

    // Add it again, then remove it while it seeds: it must leave the session too.
    h.remove(vec![id], true).unwrap();
    let id = h.add(add()).await.unwrap();
    let v = state_of(&mut rx, id, State::Completed).await;
    assert!(v.seeding.is_some());
    let folder = dl.path().join(&v.file_name);
    h.remove(vec![id], true).unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        // Listing its files is refused for as long as the session still has it.
        while h.torrent_info(list()).await.is_err() || folder.exists() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("still in the session, or its files are still there");
    h.shutdown().await;
}

#[tokio::test]
async fn refuses_links_that_are_not_torrents() {
    let (h, _rx) = Engine::start(Config {
        torrent_dht: false,
        ..Default::default()
    });
    let r = h
        .torrent_info(Source {
            magnet: Some("http://x/y".into()),
            bytes: None,
            peers: vec![],
        })
        .await;
    assert!(r.is_err());
}
