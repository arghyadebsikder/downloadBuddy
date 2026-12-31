//! HTTP on 127.0.0.1. Web pages must not get in: the Host header is checked (DNS rebinding),
//! only extension origins are accepted, and everything but pairing and the challenge needs a token.
use super::pair::{self, PairError};
use crate::ipc::{
    handlers::{self, Ctx},
    protocol,
};
use axum::{
    body::{to_bytes, Body},
    extract::{Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    response::Response,
    Router,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::{net::TcpListener, task::JoinHandle};
use tokio_util::sync::CancellationToken;

pub const PORT: u16 = 47321;
const MAX_BODY: usize = 8 * 1024 * 1024;

/// A running server. Dropping it stops it.
pub struct Bridge {
    pub port: u16,
    stop: CancellationToken,
    task: Option<JoinHandle<()>>,
}

impl Bridge {
    /// Stops and waits until the port is free again.
    pub async fn stop(mut self) {
        self.stop.cancel();
        if let Some(t) = self.task.take() {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), t).await;
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

struct Server {
    ctx: Arc<Ctx>,
    /// The only Host header we answer to.
    host: String,
}

/// Listens on 127.0.0.1:`port` (`PORT` in the app; 0 picks a free one).
pub async fn serve(port: u16, ctx: Arc<Ctx>) -> std::io::Result<Bridge> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let port = listener.local_addr()?.port();
    let server = Arc::new(Server {
        ctx,
        host: format!("127.0.0.1:{port}"),
    });
    let app = Router::new().fallback(route).with_state(server);
    let stop = CancellationToken::new();
    let stopped = stop.clone().cancelled_owned();
    let task = tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app)
            .with_graceful_shutdown(stopped)
            .await
        {
            tracing::warn!("bridge: {e}");
        }
    });
    Ok(Bridge {
        port,
        stop,
        task: Some(task),
    })
}

fn reply(status: StatusCode, body: Value) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("a valid response")
}

fn refuse(status: StatusCode, code: &str, message: &str) -> Response {
    reply(status, protocol::err(&Value::Null, code, message))
}

fn forbidden() -> Response {
    refuse(StatusCode::FORBIDDEN, "E_FORBIDDEN", "Not allowed.")
}

async fn route(State(s): State<Arc<Server>>, req: Request) -> Response {
    let headers = req.headers();
    if headers.get(header::HOST).and_then(|h| h.to_str().ok()) != Some(&s.host) {
        return forbidden();
    }
    let origin = match headers.get(header::ORIGIN) {
        None => None,
        Some(o) => {
            let extension = o.to_str().is_ok_and(|o| {
                o.starts_with("chrome-extension://") || o.starts_with("moz-extension://")
            });
            if !extension {
                return forbidden();
            }
            Some(o.clone())
        }
    };
    let mut res = answer(&s, origin.as_ref(), req).await;
    if let Some(o) = origin {
        let h = res.headers_mut();
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, o);
        h.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("authorization, content-type"),
        );
        h.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST"),
        );
    }
    res
}

async fn answer(s: &Server, origin: Option<&HeaderValue>, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let path = parts.uri.path();
    if parts.method == Method::OPTIONS && origin.is_some() {
        let mut r = Response::new(Body::empty());
        *r.status_mut() = StatusCode::NO_CONTENT;
        return r;
    }
    // The two requests without a token.
    if matches!(path, "/v1/pair" | "/v1/challenge") && parts.method == Method::POST {
        if origin.is_none() {
            return forbidden();
        }
        return if path == "/v1/pair" {
            pair(s, body).await
        } else {
            challenge(s, body).await
        };
    }
    let token = parts
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "));
    if !token.is_some_and(|t| s.ctx.engine.store.use_token(pair::hash(t))) {
        return refuse(
            StatusCode::UNAUTHORIZED,
            "E_UNAUTHORIZED",
            "Pair this browser with Download Buddy first.",
        );
    }
    let kind = match path.strip_prefix("/v1/").unwrap_or("") {
        "status" if parts.method == Method::GET || parts.method == Method::POST => "get_status",
        k @ ("hello" | "capture" | "probe" | "add" | "add_batch" | "media_check"
        | "media_preview" | "media_grab" | "media_add" | "open_app")
            if parts.method == Method::POST =>
        {
            k
        }
        _ => return refuse(StatusCode::NOT_FOUND, "E_UNKNOWN_TYPE", "Unknown request."),
    };
    let Ok(bytes) = to_bytes(body, MAX_BODY).await else {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "E_BAD_REQUEST", "Too large.");
    };
    let payload: Value = if bytes.is_empty() {
        Value::Null
    } else {
        match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => return refuse(StatusCode::BAD_REQUEST, "E_BAD_REQUEST", "Not JSON."),
        }
    };
    let origin = origin.and_then(|o| o.to_str().ok()).unwrap_or("");
    let msg = json!({ "v": protocol::PROTOCOL, "id": null, "type": kind, "payload": payload, "origin": origin });
    reply(StatusCode::OK, handlers::handle(&s.ctx, msg).await)
}

#[derive(serde::Deserialize)]
struct PairRequest {
    code: String,
    #[serde(default)]
    label: Option<String>,
}

#[derive(serde::Deserialize)]
struct Challenge {
    id: String,
    nonce: String,
}

/// Proves to a paired browser that this is the app and not something else on the port, before
/// the browser sends its token or anything private.
async fn challenge(s: &Server, body: Body) -> Response {
    let request = to_bytes(body, 4096)
        .await
        .ok()
        .and_then(|b| serde_json::from_slice::<Challenge>(&b).ok())
        .filter(|c| c.nonce.len() == 32 && c.nonce.bytes().all(|b| b.is_ascii_hexdigit()));
    let Some(c) = request else {
        return refuse(StatusCode::BAD_REQUEST, "E_BAD_REQUEST", "Bad challenge.");
    };
    match pair::prove(s.ctx.engine.store.token_hashes(), &c.id, &c.nonce) {
        Some(proof) => reply(StatusCode::OK, json!({ "proof": proof })),
        None => refuse(
            StatusCode::UNAUTHORIZED,
            "E_UNAUTHORIZED",
            "Pair this browser with Download Buddy first.",
        ),
    }
}

async fn pair(s: &Server, body: Body) -> Response {
    let request = to_bytes(body, 4096)
        .await
        .ok()
        .and_then(|b| serde_json::from_slice::<PairRequest>(&b).ok());
    let Some(p) = request else {
        return refuse(StatusCode::BAD_REQUEST, "E_BAD_REQUEST", "No pairing code.");
    };
    let label = p.label.as_deref().unwrap_or("Browser");
    let engine = &s.ctx.engine;
    match engine.pairing.complete(&engine.store, p.code.trim(), label) {
        Ok(token) => reply(StatusCode::OK, json!({ "token": token })),
        Err(PairError::WrongCode) => refuse(
            StatusCode::FORBIDDEN,
            "E_PAIR_CODE",
            "That code is wrong or has expired.",
        ),
        Err(PairError::Locked) => refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "E_PAIR_LOCKED",
            "Too many wrong codes. Get a new code in the app.",
        ),
    }
}
