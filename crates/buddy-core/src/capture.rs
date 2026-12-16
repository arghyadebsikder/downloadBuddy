//! Browser hand-off on the app side: prove we can fetch the file before the browser lets go of it.
use crate::ipc::handlers::{add_request, headers_of};
use crate::ipc::protocol::RequestContext;
use crate::{Config, DownloadId, EngineHandle, RefreshOutcome, State};
use std::sync::{Arc, Mutex};

pub enum CaptureDecision {
    Accepted {
        id: DownloadId,
        file_name: String,
        refreshed: bool,
    },
    /// A torrent, or the user asked to be consulted first: the Add dialog opens instead.
    Asked {
        torrent: bool,
    },
    Rejected {
        code: &'static str,
        reason: String,
    },
}

pub async fn evaluate_capture(
    engine: &EngineHandle,
    cfg: &Arc<Mutex<Config>>,
    rc: &RequestContext,
) -> CaptureDecision {
    let (dir, ask, min, exts) = {
        let c = cfg.lock().unwrap();
        (
            c.download_dir.clone(),
            c.ask_before_captured && !rc.confirmed,
            c.capture_min_size,
            c.capture_extensions.clone(),
        )
    };
    let headers = headers_of(
        rc.cookies.as_deref(),
        rc.referrer.as_deref(),
        &rc.user_agent,
    );
    // 3 s budget: the browser download is paused and waiting for us.
    let probe = match engine.probe_within(&rc.url, &headers, &dir, 3).await {
        Ok(p) => p,
        Err(e) => {
            return CaptureDecision::Rejected {
                code: "E_PROBE_FAILED",
                reason: e.message(),
            }
        }
    };
    if probe
        .mime
        .as_deref()
        .is_some_and(|m| m.to_ascii_lowercase().starts_with("text/html"))
    {
        return CaptureDecision::Rejected {
            code: "E_PROBE_HTML",
            reason: "The link opens a web page, not a file.".into(),
        };
    }

    // A torrent isn't kept as a file: the app asks which of its files to get.
    let torrent = |s: &str| s.to_ascii_lowercase().ends_with(".torrent");
    if [&probe.mime, &rc.mime].into_iter().flatten().any(|m| {
        m.to_ascii_lowercase()
            .starts_with("application/x-bittorrent")
    }) || torrent(&probe.base_name)
        || rc.file_name.as_deref().is_some_and(torrent)
    {
        return CaptureDecision::Asked { torrent: true };
    }

    // The browser couldn't tell the size (Firefox, chunked replies): apply the size and type rules here.
    if rc.size.is_none() {
        let ext = std::path::Path::new(&probe.base_name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let listed = exts.iter().any(|e| e.eq_ignore_ascii_case(&ext));
        if !listed && probe.size.is_some_and(|s| s < min) {
            return CaptureDecision::Rejected {
                code: "E_TOO_SMALL",
                reason: "Small file: the browser keeps it.".into(),
            };
        }
    }

    // Is this the same file as a download whose link expired? Then continue that one.
    for v in engine
        .list()
        .await
        .into_iter()
        .filter(|v| v.state == State::LinkExpired)
    {
        let Some(d) = engine.details(v.id).await else {
            continue;
        };
        let same_etag = d.etag.is_some() && d.etag == probe.etag;
        let same_file = v.size.is_some() && v.size == probe.size && v.file_name == probe.base_name;
        if same_etag || same_file {
            if let Ok(RefreshOutcome::Accepted) = engine
                .refresh_link(v.id, &rc.url, headers.clone(), false)
                .await
            {
                return CaptureDecision::Accepted {
                    id: v.id,
                    file_name: v.file_name,
                    refreshed: true,
                };
            }
        }
    }

    if ask {
        return CaptureDecision::Asked { torrent: false };
    }
    match engine.add(add_request(rc)).await {
        Ok(id) => CaptureDecision::Accepted {
            id,
            file_name: rc
                .file_name
                .clone()
                .filter(|n| !n.is_empty())
                .unwrap_or(probe.base_name),
            refreshed: false,
        },
        Err(e) => CaptureDecision::Rejected {
            code: "E_ADD_FAILED",
            reason: e.message(),
        },
    }
}
