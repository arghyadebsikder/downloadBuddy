//! The HTTP bridge: who gets in.
use buddy_core::bridge;
use buddy_core::ipc::{
    handlers::{Ctx, Hooks},
    protocol::*,
};
use buddy_core::*;
use hmac::{Hmac, Mac};
use reqwest::{header, Method, RequestBuilder, StatusCode};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};

const EXT: &str = "chrome-extension://abc";

#[derive(Default)]
struct Rec(Mutex<Vec<String>>);
impl Hooks for Rec {
    fn open_app(&self, _: Option<String>) {}
    fn open_add(&self, r: RequestContext) {
        self.0.lock().unwrap().push(r.url);
    }
    fn select_links(&self, _: AddBatch) {}
    fn captured(&self, _: DownloadId, _: &str, _: &str, _: bool) {}
}

struct Rig {
    engine: EngineHandle,
    hooks: Arc<Rec>,
    server: bridge::Bridge,
    client: reqwest::Client,
    data: tempfile::TempDir,
}

impl Rig {
    async fn new() -> Rig {
        let data = tempfile::tempdir().unwrap();
        let cfg = Config {
            ask_before_download: false,
            download_dir: data.path().into(),
            category_folders: false,
            data_dir: Some(data.path().into()),
            ..Default::default()
        };
        let (engine, _) = Engine::start(cfg.clone());
        let hooks = Arc::new(Rec::default());
        let ctx = Ctx::new(engine.clone(), Arc::new(Mutex::new(cfg)), hooks.clone());
        Rig {
            engine,
            hooks,
            server: bridge::serve(0, ctx).await.unwrap(),
            client: reqwest::Client::new(),
            data,
        }
    }

    fn to(&self, method: Method, path: &str) -> RequestBuilder {
        let url = format!("http://127.0.0.1:{}{path}", self.server.port);
        self.client.request(method, url)
    }

    async fn pair(&self, code: &str) -> (StatusCode, Value) {
        send(
            self.to(Method::POST, "/v1/pair")
                .header(header::ORIGIN, EXT)
                .body(json!({ "code": code, "label": "Edge" }).to_string()),
        )
        .await
    }
}

async fn send(r: RequestBuilder) -> (StatusCode, Value) {
    let r = r.send().await.unwrap();
    let status = r.status();
    let body = r.text().await.unwrap();
    (status, serde_json::from_str(&body).unwrap_or(Value::Null))
}

fn not(code: &str) -> String {
    format!("{:06}", (code.parse::<u32>().unwrap() + 1) % 1_000_000)
}

#[tokio::test]
async fn pairing_gives_a_token_that_works_until_revoked() {
    let rig = Rig::new().await;
    let code = rig.engine.start_pairing();
    assert_eq!(code.code.len(), 6);
    assert!(code.expires_at > now_secs() + 100);
    let (status, body) = rig.pair(&code.code).await;
    assert_eq!(status, StatusCode::OK);
    let token = body["token"].as_str().unwrap();
    assert_eq!(token.len(), 64);
    assert_eq!(
        rig.pair(&code.code).await.0,
        StatusCode::FORBIDDEN,
        "one use"
    );
    assert_eq!(rig.engine.paired_browsers()[0].label, "Edge");

    // Only the hash is on disk.
    for f in std::fs::read_dir(rig.data.path()).unwrap().flatten() {
        let bytes = std::fs::read(f.path()).unwrap_or_default();
        assert!(!bytes.windows(64).any(|w| w == token.as_bytes()));
    }

    let (status, r) = send(rig.to(Method::GET, "/v1/status").bearer_auth(token)).await;
    assert_eq!(status, StatusCode::OK, "no Origin is fine with a token");
    assert_eq!(r["payload"]["totalSpeed"], 0);
    let (_, r) = send(
        rig.to(Method::POST, "/v1/hello")
            .bearer_auth(token)
            .header(header::ORIGIN, "moz-extension://abc")
            .body(json!({ "browser": "edge", "protocol": 1 }).to_string()),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    let (_, r) = send(
        rig.to(Method::POST, "/v1/add")
            .bearer_auth(token)
            .body(json!({ "url": "https://h/a.zip" }).to_string()),
    )
    .await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(*rig.hooks.0.lock().unwrap(), ["https://h/a.zip"]);
    // The preview is one of the messages the bridge lets through (nothing listens on port 1).
    let (_, r) = send(
        rig.to(Method::POST, "/v1/media_preview")
            .bearer_auth(token)
            .body(json!({ "url": "http://127.0.0.1:1/v" }).to_string()),
    )
    .await;
    assert_eq!(r["payload"]["class"], "other", "{r}");
    let get_add = rig.to(Method::GET, "/v1/add").bearer_auth(token);
    assert_eq!(send(get_add).await.0, StatusCode::NOT_FOUND);

    rig.engine.revoke_pairings();
    let (status, _) = send(rig.to(Method::GET, "/v1/status").bearer_auth(token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// What the extension computes from its token, so it can check the server's proof.
fn expected(token: &str, nonce: &str) -> (String, String) {
    let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let key = hex(&Sha256::digest(token.as_bytes()));
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).unwrap();
    mac.update(nonce.as_bytes());
    let id = hex(&Sha256::digest(key.as_bytes()))[..16].to_string();
    (id, hex(&mac.finalize().into_bytes()))
}

#[tokio::test]
async fn the_app_proves_itself_to_a_paired_browser() {
    let rig = Rig::new().await;
    let code = rig.engine.start_pairing().code;
    let token = rig.pair(&code).await.1["token"]
        .as_str()
        .unwrap()
        .to_string();
    let nonce = "00112233445566778899aabbccddeeff";
    let (id, proof) = expected(&token, nonce);
    let ask = |body: Value| {
        rig.to(Method::POST, "/v1/challenge")
            .header(header::ORIGIN, EXT)
            .body(body.to_string())
    };

    let (status, r) = send(ask(json!({ "id": id, "nonce": nonce }))).await;
    assert_eq!(
        (status, r["proof"].as_str()),
        (StatusCode::OK, Some(&*proof))
    );
    let (status, _) = send(ask(json!({ "id": "0123456789abcdef", "nonce": nonce }))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for bad in ["00", "zz112233445566778899aabbccddeeff"] {
        let (status, _) = send(ask(json!({ "id": id, "nonce": bad }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    // Extensions only, like pairing.
    let body = json!({ "id": id, "nonce": nonce }).to_string();
    let bare = rig.to(Method::POST, "/v1/challenge").body(body.clone());
    assert_eq!(send(bare).await.0, StatusCode::FORBIDDEN);
    let web = rig
        .to(Method::POST, "/v1/challenge")
        .header(header::ORIGIN, "https://evil.example")
        .body(body);
    assert_eq!(send(web).await.0, StatusCode::FORBIDDEN);

    rig.engine.revoke_pairings();
    let (status, _) = send(ask(json!({ "id": id, "nonce": nonce }))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn keeps_out_web_pages_and_strangers() {
    let rig = Rig::new().await;
    let code = rig.engine.start_pairing().code;
    let token = rig.pair(&code).await.1["token"]
        .as_str()
        .unwrap()
        .to_string();
    let status = || rig.to(Method::GET, "/v1/status");

    assert_eq!(send(status()).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        send(status().bearer_auth("nope")).await.0,
        StatusCode::UNAUTHORIZED
    );
    // A web page, even with a token; no CORS headers for it, not even on the preflight.
    for m in [Method::GET, Method::OPTIONS] {
        let r = rig
            .to(m, "/v1/status")
            .bearer_auth(&token)
            .header(header::ORIGIN, "https://evil.example")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN);
        assert!(!r
            .headers()
            .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
    }
    let preflight = rig
        .to(Method::OPTIONS, "/v1/status")
        .header(header::ORIGIN, EXT)
        .send()
        .await
        .unwrap();
    assert_eq!(preflight.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        preflight.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        EXT
    );
    // DNS rebinding: a name that points here.
    let other = status()
        .bearer_auth(&token)
        .header(header::HOST, format!("evil.example:{}", rig.server.port));
    assert_eq!(send(other).await.0, StatusCode::FORBIDDEN);
    // Pairing needs an extension's Origin.
    let code = rig.engine.start_pairing().code;
    let bare = rig
        .to(Method::POST, "/v1/pair")
        .body(json!({ "code": code }).to_string());
    assert_eq!(send(bare).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn five_wrong_codes_lock_pairing() {
    let rig = Rig::new().await;
    assert_eq!(rig.pair("000000").await.0, StatusCode::FORBIDDEN);
    let code = rig.engine.start_pairing().code;
    for _ in 0..5 {
        assert_eq!(rig.pair(&not(&code)).await.0, StatusCode::FORBIDDEN);
    }
    assert_eq!(rig.pair(&code).await.0, StatusCode::TOO_MANY_REQUESTS);
    let code = rig.engine.start_pairing().code;
    assert_eq!(rig.pair(&code).await.0, StatusCode::OK);
    rig.server.stop().await;
}
