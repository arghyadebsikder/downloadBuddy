//! Updating the app from its GitHub releases. The release publishes `latest.json` with a signature
//! for every installer; only files signed with the key behind `plugins.updater.pubkey` in
//! tauri.conf.json are ever installed. Builds without that key (forks, local builds) never check.
use crate::{err, App, CmdErr, R};
use buddy_core::Config;
use serde::Serialize;
use serde_json::json;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State as TState};
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Default)]
pub struct Found {
    update: Mutex<Option<Update>>,
    installing: AtomicBool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    version: String,
    current: String,
}

const MARKER: &str = ".show-after-update";

/// Whether the app is starting because it has just updated itself.
pub fn take_restart_marker(data_dir: &Path) -> bool {
    std::fs::remove_file(data_dir.join(MARKER)).is_ok()
}

/// Whether this build was given a signing key and a place to look.
fn set_up(handle: &AppHandle) -> bool {
    let Some(updater) = handle.config().plugins.0.get("updater") else {
        return false;
    };
    let key = updater.get("pubkey").and_then(|k| k.as_str());
    let places = updater.get("endpoints").and_then(|e| e.as_array());
    key.is_some_and(|k| !k.trim().is_empty()) && places.is_some_and(|p| !p.is_empty())
}

fn failed(e: impl std::fmt::Display) -> CmdErr {
    err("E_UPDATE", format!("Couldn't update: {e}"))
}

/// The updater, going through the same proxy as the downloads.
fn updater(handle: &AppHandle, cfg: &Config) -> R<tauri_plugin_updater::Updater> {
    // A connection that goes quiet gives up instead of leaving the update "downloading" for ever.
    let mut b = handle
        .updater_builder()
        .timeout(Duration::from_secs(30))
        .configure_client(|c| {
            c.connect_timeout(Duration::from_secs(30))
                .read_timeout(Duration::from_secs(60))
        });
    match cfg.proxy_mode.as_str() {
        "none" => b = b.no_proxy(),
        "manual" if !cfg.proxy_url.trim().is_empty() => {
            let url = cfg.proxy_url.trim().parse().map_err(failed)?;
            b = b.proxy(url);
        }
        _ => {}
    }
    b.build().map_err(failed)
}

/// The newer version that has been released, if there is one.
#[tauri::command]
pub async fn check_update(
    handle: AppHandle,
    app: TState<'_, App>,
    found: TState<'_, Found>,
) -> R<Option<Info>> {
    if !set_up(&handle) {
        return Ok(None);
    }
    let cfg = app.cfg.lock().unwrap().clone();
    let update = updater(&handle, &cfg)?
        .check()
        .await
        .map_err(|e| err("E_UPDATE", format!("Couldn't check for updates: {e}")))?;
    let info = update.as_ref().map(|u| Info {
        version: u.version.clone(),
        current: u.current_version.clone(),
    });
    *found.update.lock().unwrap() = update;
    Ok(info)
}

/// Downloads the version `check_update` found, installs it and starts the app again. Downloads in
/// progress are saved first and continue afterwards. Progress arrives as `buddy://update` events.
#[tauri::command]
pub async fn install_update(handle: AppHandle) -> R<()> {
    let found = handle.state::<Found>();
    let Some(mut update) = found.update.lock().unwrap().clone() else {
        return Err(failed("check for updates first"));
    };
    if found.installing.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    // The check had a short time limit; an installer takes as long as it takes.
    update.timeout = None;
    let result = run(&handle, update).await;
    found.installing.store(false, Ordering::SeqCst);
    result
}

async fn run(handle: &AppHandle, update: Update) -> R<()> {
    let events = handle.clone();
    let (mut done, mut shown) = (0u64, 0u64);
    let bytes = update
        .download(
            move |chunk, total| {
                done += chunk as u64;
                // at most one event for every 256 KiB
                if done - shown >= 256 * 1024 || Some(done) == total {
                    shown = done;
                    let _ = events.emit("buddy://update", json!({ "done": done, "total": total }));
                }
            },
            || {},
        )
        .await
        .map_err(failed)?;

    let app = handle.state::<App>();
    let marker = app.data_dir.join(MARKER);
    let _ = std::fs::write(&marker, "");
    if cfg!(windows) {
        // The installer ends this program, so the downloads have to be saved before it starts.
        app.engine.shutdown().await;
        if let Err(e) = update.install(bytes) {
            eprintln!("couldn't start the installer: {e}");
            let _ = std::fs::remove_file(&marker);
            handle.restart(); // the engine is stopped: start over with the version we have
        }
    } else {
        // Files can be replaced under a running program, and the user may still refuse the
        // password question for a .deb or .rpm: stop the downloads only once it is installed.
        if let Err(e) = update.install(bytes) {
            let _ = std::fs::remove_file(&marker);
            return Err(failed(e));
        }
        app.engine.shutdown().await;
        handle.restart();
    }
    Ok(())
}
