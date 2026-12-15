//! Local server for buddy-host. Listens on 127.0.0.1 (random port) and writes `ipc.json`
//! (port + secret token) into the data folder, which only the current user can read.
//! Every connection starts with {"auth": token}; then it is one JSON message per line.
use super::{handlers, protocol::*};
use serde_json::{json, Value};
use std::{path::Path, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::broadcast,
};

const MAX_LINE: u64 = 16 * 1024 * 1024;

#[derive(Clone)]
pub struct IpcHandle {
    push: broadcast::Sender<Value>,
    pub port: u16,
}

impl IpcHandle {
    /// Tell every connected extension that settings changed inside the app.
    pub fn settings_changed(&self, cfg: &crate::Config) {
        let _ = self.push.send(push("settings_changed", ext_defaults(cfg)));
    }
}

pub async fn serve(data_dir: &Path, ctx: Arc<handlers::Ctx>) -> std::io::Result<IpcHandle> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    std::fs::create_dir_all(data_dir)?;
    let file = data_dir.join("ipc.json");
    std::fs::write(&file, json!({ "port": port, "token": token }).to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600))?;
    }
    let (push_tx, _) = broadcast::channel(16);
    let handle = IpcHandle {
        push: push_tx.clone(),
        port,
    };
    tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else {
                continue;
            };
            let (ctx, token, rx) = (ctx.clone(), token.clone(), push_tx.subscribe());
            tokio::spawn(async move {
                if let Err(e) = connection(sock, ctx, token, rx).await {
                    tracing::debug!("ipc connection ended: {e}");
                }
            });
        }
    });
    Ok(handle)
}

async fn connection(
    sock: TcpStream,
    ctx: Arc<handlers::Ctx>,
    token: String,
    mut push_rx: broadcast::Receiver<Value>,
) -> std::io::Result<()> {
    let (r, mut w) = sock.into_split();
    let mut r = BufReader::new(r);
    let mut line = String::new();
    // First line: the secret. Anything else and we hang up without answering.
    let n = tokio::time::timeout(
        Duration::from_secs(5),
        (&mut r).take(4096).read_line(&mut line),
    )
    .await??;
    let first: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
    if n == 0 || first.get("auth").and_then(Value::as_str) != Some(token.as_str()) {
        return Ok(());
    }
    let origin = first
        .get("origin")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    w.write_all(b"{\"ok\":true}\n").await?;

    // Lines are read on their own task, so waiting for one never loses data inside select!.
    let (line_tx, mut line_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    tokio::spawn(async move {
        loop {
            let mut l = String::new();
            match (&mut r).take(MAX_LINE).read_line(&mut l).await {
                Ok(n) if n > 0 => {
                    if line_tx.send(l).is_err() {
                        return;
                    }
                }
                _ => return,
            }
        }
    });
    let (reply_tx, mut reply_rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let mut subscribed = false;
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            l = line_rx.recv() => {
                let Some(l) = l else { return Ok(()) };
                let Ok(mut msg) = serde_json::from_str::<Value>(l.trim()) else {
                    send(&mut w, &err(&Value::Null, "E_BAD_REQUEST", "That wasn't valid JSON.")).await?;
                    continue;
                };
                if msg.get("origin").is_none() { msg["origin"] = Value::String(origin.clone()); }
                match msg.get("type").and_then(Value::as_str) {
                    Some("subscribe_status") => subscribed = true,
                    Some("unsubscribe_status") => subscribed = false,
                    _ => {}
                }
                // Each request is answered on its own task so a slow probe doesn't hold up the others.
                let (ctx, tx) = (ctx.clone(), reply_tx.clone());
                tokio::spawn(async move { let _ = tx.send(handlers::handle(&ctx, msg).await); });
            }
            Some(reply) = reply_rx.recv() => send(&mut w, &reply).await?,
            Ok(p) = push_rx.recv() => send(&mut w, &p).await?,
            _ = tick.tick(), if subscribed => send(&mut w, &push("status", handlers::status(&ctx).await)).await?,
        }
    }
}

async fn send(w: &mut tokio::net::tcp::OwnedWriteHalf, v: &Value) -> std::io::Result<()> {
    let mut s = v.to_string();
    s.push('\n');
    w.write_all(s.as_bytes()).await
}
