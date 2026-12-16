//! The local HTTP bridge for a browser on the same device (Android, where there is no native
//! messaging). Off unless the `bridge` feature is on.
pub mod http;
pub mod pair;

pub use self::http::{serve, Bridge, PORT};
pub use crate::store::PairedBrowser;
pub use pair::PairingCode;

use crate::EngineHandle;

impl EngineHandle {
    /// A new 6-digit code to type into the extension. It replaces the previous one.
    pub fn start_pairing(&self) -> PairingCode {
        self.pairing.start()
    }

    pub fn paired_browsers(&self) -> Vec<PairedBrowser> {
        self.store.tokens()
    }

    /// Forgets every paired browser.
    pub fn revoke_pairings(&self) {
        self.store.clear_tokens()
    }
}
