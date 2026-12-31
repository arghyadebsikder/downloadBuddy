use serde::{Deserialize, Serialize};

/// One error type with a stable code per case (guide Appendix A).
#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum BuddyError {
    #[error("timeout")]
    Timeout,
    #[error("connection reset")]
    Reset,
    #[error("dns")]
    Dns,
    #[error("tls")]
    Tls,
    #[error("HTTP {0}")]
    Http(u16),
    /// 429 (or 503 with Retry-After): the server asked us to slow down.
    #[error("throttled ({code})")]
    Throttled { code: u16, retry_after: Option<u64> },
    #[error("checksum mismatch")]
    Checksum,
    #[error("size mismatch")]
    SizeMismatch,
    #[error("file changed")]
    FileChanged,
    #[error("range not supported")]
    RangeUnsupported,
    #[error("disk full")]
    DiskFull,
    #[error("permission denied: {0}")]
    Permission(String),
    #[error("io: {0}")]
    Io(String),
    #[error("invalid url: {0}")]
    InvalidUrl(String),
    #[error("{0}")]
    Other(String),
    /// A failure with its own stable code (E_DRM, E_TOOLS_MISSING, E_SIGN_IN...) and message.
    #[error("{1}")]
    Coded(String, String),
}

pub type Result<T> = std::result::Result<T, BuddyError>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ErrorInfo {
    pub code: String,
    pub message: String,
}

impl BuddyError {
    pub fn code(&self) -> String {
        match self {
            Self::Timeout => "E_NET_TIMEOUT".into(),
            Self::Reset => "E_NET_RESET".into(),
            Self::Dns => "E_NET_DNS".into(),
            Self::Tls => "E_TLS".into(),
            Self::Http(c) if *c >= 500 => "E_HTTP_5XX".into(),
            Self::Http(c) => format!("E_HTTP_{c}"),
            Self::Throttled { code, .. } if *code >= 500 => "E_HTTP_5XX".into(),
            Self::Throttled { .. } => "E_HTTP_429".into(),
            Self::Checksum => "E_CHECKSUM".into(),
            Self::SizeMismatch => "E_SIZE_MISMATCH".into(),
            Self::FileChanged => "E_FILE_CHANGED".into(),
            Self::RangeUnsupported => "E_RANGE_UNSUPPORTED".into(),
            Self::DiskFull => "E_DISK_FULL".into(),
            Self::Permission(_) => "E_PERMISSION".into(),
            Self::Io(_) => "E_IO".into(),
            Self::InvalidUrl(_) => "E_URL".into(),
            Self::Other(_) => "E_OTHER".into(),
            Self::Coded(c, _) => c.clone(),
        }
    }

    /// Plain-language message: what happened + what to do.
    pub fn message(&self) -> String {
        match self {
            Self::Timeout => "The connection timed out. Try again.".into(),
            Self::Reset => "The connection was interrupted. Try again.".into(),
            Self::Dns => "Couldn't find the server. Check your connection.".into(),
            Self::Tls => "The site's security certificate isn't valid.".into(),
            Self::Http(404) => "File not found on the server.".into(),
            Self::Http(401) => "The server wants a username and password, or the link has expired. Add the download again with a sign-in, or refresh the link.".into(),
            Self::Http(c) if matches!(*c, 403 | 410) => {
                "The download link has expired. Refresh it to continue.".into()
            }
            Self::Http(c) => format!("The server returned an error ({c}). Try again later."),
            Self::Throttled { .. } => {
                "The server asked us to slow down. Continuing in a moment.".into()
            }
            Self::Checksum => {
                "The file is damaged (checksum doesn't match). Try downloading again.".into()
            }
            Self::SizeMismatch => "The file is incomplete. Downloading the missing part...".into(),
            Self::FileChanged => {
                "The file changed on the server, so the download restarted.".into()
            }
            Self::RangeUnsupported => "This server doesn't support resuming.".into(),
            Self::DiskFull => "Not enough space on the drive. Free up space, then resume.".into(),
            Self::Permission(_) => "Can't save to this folder. Choose another folder.".into(),
            Self::Io(e) => format!("Couldn't write the file: {e}"),
            Self::InvalidUrl(u) => format!("This isn't a valid web link: {u}"),
            Self::Other(e) => e.clone(),
            Self::Coded(_, m) => m.clone(),
        }
    }

    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            Self::Timeout | Self::Reset | Self::Dns | Self::Throttled { .. } | Self::SizeMismatch
        ) || matches!(self, Self::Http(c) if *c >= 500)
    }

    pub fn info(&self) -> ErrorInfo {
        ErrorInfo {
            code: self.code(),
            message: self.message(),
        }
    }
}

impl From<reqwest::Error> for BuddyError {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            return Self::Timeout;
        }
        let mut s = format!("{e:?}").to_lowercase();
        let mut src = std::error::Error::source(&e);
        while let Some(x) = src {
            s.push_str(&x.to_string().to_lowercase());
            src = x.source();
        }
        if s.contains("certificate") || s.contains("invalid peer") {
            Self::Tls
        } else if s.contains("dns") || s.contains("lookup") || s.contains("resolve") {
            Self::Dns
        } else if let Some(st) = e.status() {
            Self::Http(st.as_u16())
        } else {
            Self::Reset
        }
    }
}

impl From<std::io::Error> for BuddyError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind::*;
        match e.kind() {
            PermissionDenied => Self::Permission(e.to_string()),
            StorageFull => Self::DiskFull,
            _ if matches!(e.raw_os_error(), Some(112) | Some(28)) => Self::DiskFull, // Windows / Unix "disk full"
            _ => Self::Io(e.to_string()),
        }
    }
}
