//! Pairing: a short code shown in the app is exchanged once for a long token.
use crate::store::Store;
use hmac::{Hmac, Mac};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

const CODE_LIFE: Duration = Duration::from_secs(120);
const MAX_WRONG: u8 = 5;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingCode {
    pub code: String,
    /// Unix time in seconds.
    pub expires_at: i64,
}

#[derive(Debug, PartialEq)]
pub enum PairError {
    WrongCode,
    /// Too many wrong codes: only a new code helps.
    Locked,
}

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Open {
        code: String,
        until: Instant,
        wrong: u8,
    },
    Locked,
}

#[derive(Default)]
pub struct Pairing(Mutex<Stage>);

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::fill(&mut b).expect("the system's random numbers");
    b
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// What is stored in place of a token.
pub fn hash(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

/// HMAC-SHA256 of `nonce`, keyed with the stored hash whose short id is `id`. The browser holds
/// the token, so it can work out the same; something that only has the port cannot.
pub(crate) fn prove(hashes: Vec<String>, id: &str, nonce: &str) -> Option<String> {
    let key = hashes.into_iter().find(|k| &hash(k)[..16] == id)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("any key length");
    mac.update(nonce.as_bytes());
    Some(hex(&mac.finalize().into_bytes()))
}

impl Pairing {
    pub(crate) fn start(&self) -> PairingCode {
        let code = format!("{:06}", u64::from_le_bytes(random()) % 1_000_000);
        *self.0.lock().unwrap() = Stage::Open {
            code: code.clone(),
            until: Instant::now() + CODE_LIFE,
            wrong: 0,
        };
        PairingCode {
            code,
            expires_at: crate::now_secs() + CODE_LIFE.as_secs() as i64,
        }
    }

    /// Trades the code for a new token.
    pub(crate) fn complete(
        &self,
        store: &Store,
        given: &str,
        label: &str,
    ) -> Result<String, PairError> {
        let mut stage = self.0.lock().unwrap();
        match &mut *stage {
            Stage::Locked => return Err(PairError::Locked),
            Stage::Idle => return Err(PairError::WrongCode),
            Stage::Open { code, until, wrong } => {
                if Instant::now() > *until {
                    *stage = Stage::Idle;
                    return Err(PairError::WrongCode);
                }
                if code != given {
                    *wrong += 1;
                    if *wrong >= MAX_WRONG {
                        *stage = Stage::Locked;
                    }
                    return Err(PairError::WrongCode);
                }
            }
        }
        *stage = Stage::Idle; // one use
        let token = hex(&random::<32>());
        store.add_token(hash(&token), label.chars().take(64).collect());
        Ok(token)
    }
}
