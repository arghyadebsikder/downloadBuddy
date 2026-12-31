//! One function per message type. Transport-agnostic: the desktop pipe/socket server and the
//! Android HTTP bridge both call `handle`.
use super::protocol::*;
use crate::capture::{self, CaptureDecision};
use crate::{http, AddRequest, Config, DownloadId, EngineHandle, State};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// What the app does in response (open a dialog, show a toast…). Implemented by the desktop shell.
pub trait Hooks: Send + Sync {
    fn open_app(&self, view: Option<String>);
    fn open_add(&self, req: RequestContext);
    fn select_links(&self, batch: AddBatch);
    fn captured(&self, id: DownloadId, file_name: &str, browser: &str, refreshed: bool);
    /// "Download this video": `url` is the page or the stream link, `file_name` the page title.
    fn open_media(&self, _req: RequestContext) {}
    /// The person ticked "don't ask again" in the browser's window: the app's setting follows.
    fn set_ask_before_download(&self, _on: bool) {}
    /// Shows the system's folder picker (the browser's window has none). Blocks until it closes.
    fn pick_folder(&self, _start: Option<String>) -> Option<String> {
        None
    }
}

pub struct Ctx {
    pub engine: EngineHandle,
    pub cfg: Arc<Mutex<Config>>,
    pub hooks: Arc<dyn Hooks>,
    /// Browsers whose extension said hello during this run (for the Settings status chips).
    pub seen: Mutex<HashMap<String, i64>>,
}

impl Ctx {
    pub fn new(engine: EngineHandle, cfg: Arc<Mutex<Config>>, hooks: Arc<dyn Hooks>) -> Arc<Ctx> {
        Arc::new(Ctx {
            engine,
            cfg,
            hooks,
            seen: Default::default(),
        })
    }
    pub fn seen_browsers(&self) -> Vec<String> {
        self.seen.lock().unwrap().keys().cloned().collect()
    }
}

fn bad(id: &Value, m: &str) -> Value {
    err(id, "E_BAD_REQUEST", m)
}

fn long(s: &str, n: usize) -> bool {
    s.len() > n || s.chars().any(|ch| ch.is_control())
}

fn is_magnet(url: &str) -> bool {
    url.starts_with("magnet:?") && !long(url, 8192)
}

/// Rejects anything that isn't a plain http(s) request with sane field sizes.
pub fn validate(c: &mut RequestContext) -> Result<(), String> {
    if c.url.len() > 8192 || http::check_url(&c.url).is_err() {
        return Err("The link must be a web address (http or https).".into());
    }
    validate_fields(c)
}

fn validate_fields(c: &mut RequestContext) -> Result<(), String> {
    for u in [&c.final_url, &c.referrer].into_iter().flatten() {
        if u.len() > 8192 {
            return Err("A link is too long.".into());
        }
    }
    if c.referrer
        .as_deref()
        .is_some_and(|r| http::check_url(r).is_err())
    {
        c.referrer = None; // a referrer that isn't http(s) is just dropped
    }
    // Only a full path, as the folder picker gives it, is taken as a folder.
    if c.dir
        .as_deref()
        .is_some_and(|d| long(d, 1024) || !std::path::Path::new(d).is_absolute())
    {
        c.dir = None;
    }
    if long(&c.user_agent, 1024)
        || c.file_name.as_deref().is_some_and(|n| long(n, 512))
        || c.cookies.as_deref().is_some_and(|k| long(k, 64 * 1024))
    {
        return Err("A field is too long or has invalid characters.".into());
    }
    c.browser = browser_id(&c.browser).into();
    Ok(())
}

/// Cookie, Referer and User-Agent as request headers.
pub fn headers_of(
    browser_cookies: Option<&str>,
    referrer: Option<&str>,
    ua: &str,
) -> Vec<(String, String)> {
    let mut h = vec![];
    if let Some(c) = browser_cookies.filter(|c| !c.trim().is_empty()) {
        h.push(("Cookie".into(), c.trim().into()));
    }
    if let Some(r) = referrer.filter(|r| !r.is_empty()) {
        h.push(("Referer".into(), r.into()));
    }
    if !ua.trim().is_empty() {
        h.push(("User-Agent".into(), ua.trim().into()));
    }
    h
}

pub async fn handle(ctx: &Ctx, msg: Value) -> Value {
    let id = msg.get("id").cloned().unwrap_or(Value::Null);
    let kind = msg.get("type").and_then(Value::as_str).unwrap_or("");
    let payload = msg.get("payload").cloned().unwrap_or(Value::Null);
    let origin = msg
        .get("origin")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    match kind {
        "hello" => {
            let h: Hello = serde_json::from_value(payload).unwrap_or_default();
            let browser = browser_id(&h.browser);
            ctx.seen
                .lock()
                .unwrap()
                .insert(browser.into(), crate::now_secs());
            if h.protocol != PROTOCOL {
                return err(
                    &id,
                    "E_PROTOCOL",
                    "Please update Download Buddy to use this extension.",
                );
            }
            let c = ctx.cfg.lock().unwrap().clone();
            tracing::info!(
                "extension hello from {browser} {} ({origin})",
                h.ext_version
            );
            ok(
                &id,
                json!({ "appVersion": env!("CARGO_PKG_VERSION"), "protocol": PROTOCOL, "defaults": ext_defaults(&c) }),
            )
        }
        // Settings the browser window can change: only "don't ask again" for now.
        "pick_folder" => {
            let start = payload
                .get("start")
                .and_then(Value::as_str)
                .map(String::from);
            let hooks = ctx.hooks.clone();
            let picked = tokio::task::spawn_blocking(move || hooks.pick_folder(start))
                .await
                .ok()
                .flatten();
            ok(&id, json!({ "folder": picked }))
        }
        "set_pref" => {
            if let Some(on) = payload.get("askBeforeDownload").and_then(Value::as_bool) {
                ctx.hooks.set_ask_before_download(on);
            }
            ok(&id, json!({}))
        }
        "capture" => {
            let Ok(mut rc) = serde_json::from_value::<RequestContext>(payload) else {
                return bad(&id, "Malformed capture request.");
            };
            if let Err(m) = validate(&mut rc) {
                return bad(&id, &m);
            }
            match capture::evaluate_capture(&ctx.engine, &ctx.cfg, &rc).await {
                CaptureDecision::Accepted {
                    id: dl,
                    file_name,
                    refreshed,
                } => {
                    ctx.hooks.captured(dl, &file_name, &rc.browser, refreshed);
                    ok(
                        &id,
                        json!({ "accepted": true, "downloadId": dl.to_string(), "refreshed": refreshed }),
                    )
                }
                CaptureDecision::Asked { torrent } => {
                    // The browser's type can be generic: tell the dialog what the probe found.
                    if torrent {
                        rc.mime = Some("application/x-bittorrent".into());
                    }
                    ctx.hooks.open_add(rc);
                    ok(&id, json!({ "accepted": true }))
                }
                CaptureDecision::Rejected { code, reason } => ok(
                    &id,
                    json!({ "accepted": false, "reason": reason, "code": code }),
                ),
            }
        }
        "add" => {
            let Ok(mut rc) = serde_json::from_value::<RequestContext>(payload) else {
                return bad(&id, "Malformed add request.");
            };
            // A magnet link can't be captured or probed, but the app can be asked to open it.
            let checked = if is_magnet(&rc.url) {
                validate_fields(&mut rc)
            } else {
                validate(&mut rc)
            };
            if let Err(m) = checked {
                return bad(&id, &m);
            }
            ctx.hooks.open_add(rc);
            ok(&id, json!({}))
        }
        "add_batch" => {
            let Ok(mut b) = serde_json::from_value::<AddBatch>(payload) else {
                return bad(&id, "Malformed link list.");
            };
            if b.links.len() > MAX_LINKS {
                return bad(&id, "Too many links (the limit is 5,000).");
            }
            b.links
                .retain(|l| l.url.len() <= 8192 && http::check_url(&l.url).is_ok());
            b.browser = browser_id(&b.browser).into();
            if b.links.is_empty() {
                return bad(&id, "No downloadable links were found on this page.");
            }
            ctx.hooks.select_links(b);
            ok(&id, json!({}))
        }
        "media_grab" => {
            let Ok(mut rc) = serde_json::from_value::<RequestContext>(payload) else {
                return bad(&id, "Malformed video request.");
            };
            if let Err(m) = validate(&mut rc) {
                return bad(&id, &m);
            }
            ctx.hooks.open_media(rc);
            ok(&id, json!({}))
        }
        "media_check" => {
            let Ok(mut rc) = serde_json::from_value::<RequestContext>(payload) else {
                return bad(&id, "Malformed video request.");
            };
            if let Err(m) = validate(&mut rc) {
                return bad(&id, &m);
            }
            let h = headers_of(
                rc.cookies.as_deref(),
                rc.referrer.as_deref(),
                &rc.user_agent,
            );
            let r = tokio::time::timeout(
                std::time::Duration::from_secs(25),
                ctx.engine.resolve(&rc.url, &h, false),
            )
            .await;
            match r {
                Ok(Ok(res)) => ok(&id, serde_json::to_value(res).unwrap_or(Value::Null)),
                Ok(Err(e)) => err(&id, &e.code(), &e.message()),
                Err(_) => err(&id, "E_NET_TIMEOUT", "Checking the page took too long."),
            }
        }
        // Title and picture while `media_check` is still working. A page that can't be read is
        // not an error: the window just shows less.
        "media_preview" => {
            let Ok(mut rc) = serde_json::from_value::<RequestContext>(payload) else {
                return bad(&id, "Malformed video request.");
            };
            if let Err(m) = validate(&mut rc) {
                return bad(&id, &m);
            }
            let h = headers_of(
                rc.cookies.as_deref(),
                rc.referrer.as_deref(),
                &rc.user_agent,
            );
            let p = ctx.engine.preview(&rc.url, &h).await.unwrap_or_default();
            ok(
                &id,
                json!({ "title": p.title, "uploader": p.uploader, "thumbnail": p.thumbnail,
                        "class": crate::media::sites::classify(&rc.url) }),
            )
        }
        // What the browser's own dialog shows before the person decides: name, size, folder.
        "probe" => {
            let Ok(mut rc) = serde_json::from_value::<RequestContext>(payload) else {
                return bad(&id, "Malformed request.");
            };
            if let Err(m) = validate(&mut rc) {
                return bad(&id, &m);
            }
            let h = headers_of(
                rc.cookies.as_deref(),
                rc.referrer.as_deref(),
                &rc.user_agent,
            );
            let (dir, sorted) = {
                let c = ctx.cfg.lock().unwrap();
                (c.download_dir.clone(), c.category_folders)
            };
            // A folder picked by hand is used as it is, with no sorting into type folders.
            let (dir, sorted) = match rc.dir.as_deref().filter(|d| !d.trim().is_empty()) {
                Some(d) => (std::path::PathBuf::from(d), false),
                None => (dir, sorted),
            };
            match ctx.engine.probe_within(&rc.url, &h, &dir, 8).await {
                Ok(p) => {
                    let name = rc
                        .file_name
                        .clone()
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or_else(|| p.base_name.clone());
                    let folder = if sorted {
                        crate::category::sorted_dir(&dir, &name, p.mime.as_deref())
                    } else {
                        dir
                    };
                    let exists = folder.join(crate::http::naming::sanitize(&name)).is_file();
                    let in_list = ctx.engine.list().await.iter().any(|v| {
                        v.url == rc.url && !matches!(v.state, State::Failed | State::Completed)
                    });
                    let torrent = name.to_ascii_lowercase().ends_with(".torrent")
                        || p.mime
                            .as_deref()
                            .is_some_and(|m| m.starts_with("application/x-bittorrent"));
                    ok(
                        &id,
                        json!({ "fileName": name, "size": p.size, "resumable": p.ranges,
                                "mime": p.mime, "folder": folder.to_string_lossy(), "torrent": torrent,
                                "exists": exists, "inList": in_list }),
                    )
                }
                Err(e) => err(&id, &e.code(), &e.message()),
            }
        }
        // A video page the person chose a quality for (in the browser's dialog, or automatically).
        "media_add" => {
            let Ok(mut rc) = serde_json::from_value::<RequestContext>(payload.clone()) else {
                return bad(&id, "Malformed video request.");
            };
            if let Err(m) = validate(&mut rc) {
                return bad(&id, &m);
            }
            let text = |k: &str| {
                payload
                    .get(k)
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(String::from)
            };
            let (container, subs, default_preset) = {
                let c = ctx.cfg.lock().unwrap();
                (c.media_container.clone(), c.media_subs, c.media_quality)
            };
            let preset = payload
                .get("preset")
                .and_then(|p| serde_json::from_value(p.clone()).ok())
                .unwrap_or(default_preset);
            let spec = crate::media::ytdlp::MediaSpec {
                preset,
                container,
                subs,
                title: text("title"),
                thumbnail: text("thumbnail"),
                live: payload
                    .get("live")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                ..Default::default()
            };
            let req = crate::media::resolver::media_request(
                &rc.url,
                spec,
                None,
                headers_of(
                    rc.cookies.as_deref(),
                    rc.referrer.as_deref(),
                    &rc.user_agent,
                ),
                Some(rc.browser.clone()),
            );
            let mut req = req;
            req.start = rc.start.unwrap_or(true);
            let name = req.file_name.clone().unwrap_or_default();
            match ctx.engine.add(req).await {
                Ok(dl) => {
                    ctx.hooks.captured(dl, &name, &rc.browser, false);
                    ok(
                        &id,
                        json!({ "downloadId": dl.to_string(), "fileName": name }),
                    )
                }
                Err(e) => err(&id, &e.code(), &e.message()),
            }
        }
        "get_status" => ok(&id, status(ctx).await),
        "open_app" => {
            let view = payload
                .get("view")
                .and_then(Value::as_str)
                .map(String::from);
            ctx.hooks.open_app(view);
            ok(&id, json!({}))
        }
        // handled by the connection itself
        "subscribe_status" | "unsubscribe_status" => ok(&id, json!({})),
        _ => err(&id, "E_UNKNOWN_TYPE", "Unknown message type."),
    }
}

pub async fn status(ctx: &Ctx) -> Value {
    let list = ctx.engine.list().await;
    let active: Vec<_> = list
        .iter()
        .filter(|v| matches!(v.state, State::Downloading | State::Probing | State::Verifying))
        .take(20)
        .map(|v| {
            let progress = v.size.filter(|s| *s > 0).map(|s| v.downloaded as f64 / s as f64).unwrap_or(0.0);
            json!({ "id": v.id.to_string(), "fileName": v.file_name, "progress": progress.min(1.0), "speed": v.speed, "state": v.state.as_str() })
        })
        .collect();
    let total: u64 = list
        .iter()
        .filter(|v| v.state == State::Downloading)
        .map(|v| v.speed)
        .sum();
    json!({ "active": active, "totalSpeed": total })
}

/// Start the download for a context (used by capture and by the Select-links dialog).
pub fn add_request(c: &RequestContext) -> AddRequest {
    AddRequest {
        url: c.url.clone(),
        file_name: c.file_name.clone().filter(|n| !n.trim().is_empty()),
        headers: headers_of(c.cookies.as_deref(), c.referrer.as_deref(), &c.user_agent),
        source: Some(c.browser.clone()),
        start: c.start.unwrap_or(true),
        replace_existing: c.replace_existing,
        dir: c
            .dir
            .clone()
            .filter(|d| !d.trim().is_empty())
            .map(Into::into),
        ..Default::default()
    }
}
