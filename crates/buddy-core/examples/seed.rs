//! Test helper: makes a torrent of a folder and uploads it.
//!   seed <folder> <tracker announce url> <out.torrent>
//! Prints the port it listens on, then runs until stopped.
use librqbit::{
    AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerOptions, Session, SessionOptions,
};
use std::path::PathBuf;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let (folder, tracker, out) = (PathBuf::from(&a[1]), a[2].clone(), a[3].clone());
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(2);
    let t = librqbit::create_torrent(
        &folder,
        CreateTorrentOptions {
            trackers: vec![tracker],
            piece_length: Some(65536),
            ..Default::default()
        },
        &spawner,
    )
    .await?;
    let data = t.as_bytes()?.to_vec();
    std::fs::write(out, &data)?;
    let session = Session::new_with_opts(
        folder.clone(),
        SessionOptions {
            dht: None,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions {
                listen_addr: "127.0.0.1:0".parse()?,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await?;
    let opts = AddTorrentOptions {
        overwrite: true,
        output_folder: Some(folder.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let h = session
        .add_torrent(AddTorrent::from_bytes(data), Some(opts))
        .await?
        .into_handle()
        .ok_or("not added")?;
    h.wait_until_completed().await?;
    println!("{}", session.listen_addr().ok_or("not listening")?.port());
    std::future::pending::<()>().await;
    Ok(())
}
