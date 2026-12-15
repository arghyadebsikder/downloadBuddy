use crate::error::BuddyError;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum ErrorClass {
    /// Server hiccup: retry with backoff.
    Transient,
    /// Connection problems: wait for the network, then retry.
    Network,
    /// The server asked us to slow down.
    Throttled {
        retry_after: Option<Duration>,
    },
    LinkExpired,
    FileChanged,
    DiskFull,
    Fatal,
}

/// `started`: the download had already received data (so a 404 means the link went stale).
pub fn classify(e: &BuddyError, started: bool) -> ErrorClass {
    use BuddyError::*;
    match e {
        Timeout | Reset | Dns => ErrorClass::Network,
        Throttled { retry_after, .. } => ErrorClass::Throttled {
            retry_after: retry_after.map(Duration::from_secs),
        },
        Http(c) if matches!(*c, 500 | 502 | 503 | 504) => ErrorClass::Transient,
        Http(c) if matches!(*c, 401 | 403 | 410) => ErrorClass::LinkExpired,
        Http(404) if started => ErrorClass::LinkExpired,
        FileChanged => ErrorClass::FileChanged,
        DiskFull => ErrorClass::DiskFull,
        SizeMismatch => ErrorClass::Transient,
        _ => ErrorClass::Fatal,
    }
}

/// 1, 2, 4, 8, 16, 32, 60, 60… seconds with 20% jitter; Retry-After is honoured up to 10 minutes.
pub fn next_delay(attempt: u32, retry_after: Option<Duration>) -> Duration {
    if let Some(ra) = retry_after {
        return ra.min(Duration::from_secs(600));
    }
    let base = (1u64 << attempt.saturating_sub(1).min(6)).min(60) as f64;
    Duration::from_secs_f64(base * (0.8 + fastrand::f64() * 0.4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification_table() {
        use BuddyError::*;
        assert_eq!(classify(&Timeout, false), ErrorClass::Network);
        assert_eq!(classify(&Http(503), false), ErrorClass::Transient);
        assert_eq!(classify(&Http(403), true), ErrorClass::LinkExpired);
        assert_eq!(classify(&Http(404), true), ErrorClass::LinkExpired);
        assert_eq!(classify(&Http(404), false), ErrorClass::Fatal);
        assert_eq!(
            classify(
                &Throttled {
                    code: 429,
                    retry_after: Some(5)
                },
                false
            ),
            ErrorClass::Throttled {
                retry_after: Some(Duration::from_secs(5))
            }
        );
        assert_eq!(classify(&FileChanged, true), ErrorClass::FileChanged);
        assert_eq!(classify(&DiskFull, true), ErrorClass::DiskFull);
        assert_eq!(classify(&Permission("x".into()), true), ErrorClass::Fatal);
        assert_eq!(classify(&Tls, true), ErrorClass::Fatal);
    }

    #[test]
    fn backoff_sequence() {
        let secs: Vec<f64> = (1..=9).map(|a| next_delay(a, None).as_secs_f64()).collect();
        let base = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 60.0, 60.0, 60.0];
        for (s, b) in secs.iter().zip(base) {
            assert!(*s >= b * 0.8 - 1e-9 && *s <= b * 1.2 + 1e-9, "{s} vs {b}");
        }
        assert_eq!(
            next_delay(1, Some(Duration::from_secs(5000))),
            Duration::from_secs(600)
        );
        assert_eq!(
            next_delay(1, Some(Duration::from_secs(7))),
            Duration::from_secs(7)
        );
    }
}
