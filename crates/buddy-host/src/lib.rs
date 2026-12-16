//! Native messaging host: the browser starts this tiny program for every connection and talks to it
//! over stdin/stdout (4-byte length + JSON). It relays to the running app through a local socket,
//! and starts the app if it isn't running. Never print to stdout: only framed messages belong there.
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Largest message the browser may send us.
pub const MAX_IN: usize = 8 * 1024 * 1024;
/// Largest message we may send the browser (its own limit).
pub const MAX_OUT: usize = 1024 * 1024;

/// Reads one frame; `None` at a clean end of input.
pub fn read_frame<R: Read>(r: &mut R) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let n = u32::from_ne_bytes(len) as usize;
    if n > MAX_IN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("frame of {n} bytes is too large"),
        ));
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf)?;
    Ok(Some(buf))
}

pub fn write_frame<W: Write>(w: &mut W, data: &[u8]) -> io::Result<()> {
    if data.len() > MAX_OUT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too large for the browser",
        ));
    }
    w.write_all(&(data.len() as u32).to_ne_bytes())?;
    w.write_all(data)?;
    w.flush()
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("BUDDY_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::data_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("DownloadBuddy")
        })
}

/// Chrome passes the extension origin; Firefox passes the manifest path and the extension ID.
pub fn origin_from_args(args: &[String]) -> String {
    args.iter()
        .find(|a| {
            a.starts_with("chrome-extension://") || a.contains('@') && !a.contains(['\\', '/'])
        })
        .cloned()
        .unwrap_or_default()
}

fn app_exe() -> PathBuf {
    if let Some(p) = std::env::var_os("BUDDY_APP") {
        return PathBuf::from(p);
    }
    let name = if cfg!(windows) {
        "download-buddy.exe"
    } else {
        "download-buddy"
    };
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .unwrap_or_else(|| PathBuf::from(name))
}

/// Starts the app hidden in the background. False when launching is switched off.
fn launch_app() -> bool {
    if std::env::var_os("BUDDY_NO_LAUNCH").is_some() {
        return false;
    }
    let mut cmd = std::process::Command::new(app_exe());
    cmd.arg("--background")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008 | 0x0800_0000); // DETACHED_PROCESS | CREATE_NO_WINDOW
    }
    cmd.spawn().is_ok()
}

fn try_connect(dir: &Path, origin: &str) -> Option<TcpStream> {
    let info: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("ipc.json")).ok()?).ok()?;
    let port = info.get("port")?.as_u64()? as u16;
    let token = info.get("token")?.as_str()?;
    let mut s =
        TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2)).ok()?;
    s.write_all(format!("{}\n", json!({ "auth": token, "origin": origin })).as_bytes())
        .ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    // Read the answer byte by byte: a buffered reader could swallow a push that follows it.
    let mut line = Vec::new();
    let mut b = [0u8; 1];
    while line.len() < 1024 {
        s.read_exact(&mut b).ok()?;
        if b[0] == b'\n' {
            break;
        }
        line.push(b[0]);
    }
    s.set_read_timeout(None).ok()?;
    (serde_json::from_slice::<Value>(&line).ok()?.get("ok")? == &Value::Bool(true)).then_some(s)
}

/// Connects to the running app; with `launch` it also starts the app and retries every 250 ms.
pub fn connect_app(dir: &Path, origin: &str, launch: bool, wait: Duration) -> Option<TcpStream> {
    if let Some(s) = try_connect(dir, origin) {
        return Some(s);
    }
    if !launch {
        return None;
    }
    if !launch_app() {
        return None;
    }
    let end = Instant::now() + wait;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(250));
        if let Some(s) = try_connect(dir, origin) {
            return Some(s);
        }
    }
    None
}

fn unavailable(id: &Value) -> Value {
    json!({ "v": 1, "re": id, "ok": false, "error": { "code": "E_APP_UNAVAILABLE", "message": "Download Buddy isn't running." } })
}

/// Runs both relay directions until the browser closes stdin or the app goes away.
///
/// The app is only started when the extension asks for it (`open_app`) or a download needs it
/// (`capture`); merely opening the browser, or quitting the app, never brings it back by itself.
pub fn run<R: Read + Send + 'static, W: Write>(
    mut input: R,
    output: &mut W,
    dir: &Path,
    origin: &str,
    wait: Duration,
) -> io::Result<()> {
    let mut first: Option<Vec<u8>> = None;
    let sock = match connect_app(dir, origin, false, wait) {
        Some(s) => s,
        None => {
            // Tell the extension, then wait for something that justifies starting the app.
            write_frame(output, json!({ "v": 1, "type": "error", "error": { "code": "E_APP_UNAVAILABLE", "message": "Download Buddy isn't running." } }).to_string().as_bytes())?;
            loop {
                let Some(frame) = read_frame(&mut input)? else {
                    return Ok(());
                };
                let msg: Value = serde_json::from_slice(&frame).unwrap_or(Value::Null);
                let kind = msg.get("type").and_then(Value::as_str).unwrap_or("");
                // Only these justify starting the app; anything else just checks whether it is up now.
                let launch = matches!(kind, "open_app" | "capture" | "probe");
                let budget = if matches!(kind, "capture" | "probe") {
                    wait.min(Duration::from_secs(4))
                } else {
                    wait
                };
                if let Some(s) = connect_app(dir, origin, launch, budget) {
                    first = Some(frame);
                    break s;
                }
                write_frame(
                    output,
                    unavailable(msg.get("id").unwrap_or(&Value::Null))
                        .to_string()
                        .as_bytes(),
                )?;
            }
        }
    };
    let mut to_app = sock.try_clone()?;
    let send_line = |to_app: &mut TcpStream, frame: Vec<u8>| -> bool {
        let Ok(text) = String::from_utf8(frame) else {
            return true;
        };
        to_app
            .write_all(text.replace(['\r', '\n'], " ").as_bytes())
            .and_then(|_| to_app.write_all(b"\n"))
            .is_ok()
    };
    if let Some(f) = first {
        send_line(&mut to_app, f);
    }
    // browser -> app: one JSON line per frame
    std::thread::spawn(move || {
        while let Ok(Some(frame)) = read_frame(&mut input) {
            if !send_line(&mut to_app, frame) {
                break;
            }
        }
        let _ = to_app.shutdown(std::net::Shutdown::Both); // browser closed: end the relay
    });
    // app -> browser
    let mut lines = BufReader::new(sock);
    let mut line = String::new();
    loop {
        line.clear();
        if lines.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let t = line.trim();
        if !t.is_empty() {
            write_frame(output, t.as_bytes())?;
        }
    }
}
