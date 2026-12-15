use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let origin = buddy_host::origin_from_args(&args);
    let wait = std::env::var("BUDDY_CONNECT_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_secs(10));
    let mut out = std::io::stdout().lock();
    if let Err(e) = buddy_host::run(
        std::io::stdin(),
        &mut out,
        &buddy_host::data_dir(),
        &origin,
        wait,
    ) {
        // stdout belongs to the browser: log to stderr only
        eprintln!("buddy-host: {e}");
    }
}
