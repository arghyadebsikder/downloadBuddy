//! What Kotlin implements for the engine, and the adapters to buddy-core's own traits.
use crate::{json, FfiError};
use buddy_core::ipc::{
    handlers::Hooks,
    protocol::{AddBatch, RequestContext},
};
use buddy_core::{media::MediaBackend, DownloadId};
use std::sync::Arc;

/// Engine events as JSON ({"type","data"}), on one thread of their own.
#[uniffi::export(callback_interface)]
pub trait EventListener: Send + Sync {
    fn on_event(&self, event_json: String);
}

/// What the paired browser asked the app to do.
#[uniffi::export(callback_interface)]
pub trait BridgeHooks: Send + Sync {
    fn open_app(&self, view: Option<String>);
    fn open_add(&self, ctx_json: String);
    fn select_links(&self, batch_json: String);
    fn open_media(&self, ctx_json: String);
    fn captured(&self, id: String, file_name: String, browser: String, refreshed: bool);
}

#[derive(uniffi::Record)]
pub struct MediaExit {
    pub exit_code: i32,
    pub stderr_tail: String,
}

/// Takes yt-dlp's stdout, one line at a time, while a download runs.
#[derive(uniffi::Object)]
pub struct LineSink(Box<dyn Fn(&str) + Send + Sync>);

#[uniffi::export]
impl LineSink {
    pub fn line(&self, stdout_line: String) {
        (self.0)(&stdout_line)
    }
}

/// Runs yt-dlp. The calls block; the engine makes them on its blocking threads.
#[uniffi::export(callback_interface)]
pub trait MediaGateway: Send + Sync {
    /// Runs to the end and returns stdout; a failure carries stderr in `detail`.
    fn info(&self, process_id: String, args: Vec<String>) -> Result<String, FfiError>;
    fn download(&self, process_id: String, args: Vec<String>, sink: Arc<LineSink>) -> MediaExit;
    fn cancel(&self, process_id: String);
}

pub(crate) struct Gateway(pub Box<dyn MediaGateway>);

impl MediaBackend for Gateway {
    fn info(&self, process_id: &str, args: Vec<String>) -> Result<String, String> {
        self.0
            .info(process_id.into(), args)
            .map_err(|FfiError::Failed { detail, .. }| detail)
    }

    fn download(
        &self,
        process_id: &str,
        args: Vec<String>,
        on_line: Box<dyn Fn(&str) + Send + Sync>,
    ) -> buddy_core::media::MediaExit {
        let r = self
            .0
            .download(process_id.into(), args, Arc::new(LineSink(on_line)));
        buddy_core::media::MediaExit {
            exit_code: r.exit_code,
            stderr_tail: r.stderr_tail,
        }
    }

    fn cancel(&self, process_id: &str) {
        self.0.cancel(process_id.into())
    }
}

pub(crate) struct Bridged(pub Box<dyn BridgeHooks>);

impl Hooks for Bridged {
    fn open_app(&self, view: Option<String>) {
        self.0.open_app(view)
    }
    fn open_add(&self, req: RequestContext) {
        self.0.open_add(json(&req))
    }
    fn select_links(&self, batch: AddBatch) {
        self.0.select_links(json(&batch))
    }
    fn open_media(&self, req: RequestContext) {
        self.0.open_media(json(&req))
    }
    fn captured(&self, id: DownloadId, file_name: &str, browser: &str, refreshed: bool) {
        self.0
            .captured(id.to_string(), file_name.into(), browser.into(), refreshed)
    }
}
