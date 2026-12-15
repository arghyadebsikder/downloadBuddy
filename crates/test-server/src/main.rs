use sha2::{Digest, Sha256};

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    // `test-server sha256 <size> <seed>` prints the SHA-256 of what /file/<size>?seed=<seed> serves.
    if a.first().map(String::as_str) == Some("sha256") {
        let (size, seed): (u64, u64) = (
            a[1].parse().unwrap(),
            a.get(2).and_then(|s| s.parse().ok()).unwrap_or(1),
        );
        let (mut h, mut buf, mut off) = (Sha256::new(), vec![0u8; 1 << 20], 0u64);
        while off < size {
            let n = (size - off).min(buf.len() as u64) as usize;
            test_server::fill(seed, 0, off, &mut buf[..n]);
            h.update(&buf[..n]);
            off += n as u64;
        }
        println!("{:x}", h.finalize());
        return;
    }
    let port: u16 = a.first().and_then(|p| p.parse().ok()).unwrap_or(8099);
    let addr = test_server::serve(([127, 0, 0, 1], port).into()).await;
    println!("test-server listening on http://{addr}");
    std::future::pending::<()>().await;
}
