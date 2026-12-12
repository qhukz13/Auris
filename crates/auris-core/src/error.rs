use serde::{Deserialize, Serialize};

/// Every failure the core reports. `kind()` is the stable, UI-facing classification.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No connection, DNS failure, timeout, 5xx: worth retrying later.
    #[error("network error: {0}")]
    Network(String),
    /// The stored session is gone or was rejected; the user must sign in again.
    #[error("not signed in or session expired")]
    SessionExpired,
    /// YouTube refused this item (region, removed, age check...). Message is YouTube's.
    #[error("unplayable: {0}")]
    Unplayable(String),
    /// Premium-quality streams need a Premium account; this build has no non-Premium path.
    #[error("YouTube Music Premium is required for playback")]
    PremiumRequired,
    /// YouTube changed something we parse or solve; needs a code or solver update.
    #[error("unexpected response from YouTube: {0}")]
    Protocol(String),
    /// YouTube rejected a write (like, playlist edit).
    #[error("YouTube rejected the change: {0}")]
    Rejected(String),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("{0}")]
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    Network,
    SessionExpired,
    Unplayable,
    PremiumRequired,
    Protocol,
    Rejected,
    Storage,
    Other,
}

impl Error {
    pub fn kind(&self) -> ErrorKind {
        match self {
            Error::Network(_) => ErrorKind::Network,
            Error::SessionExpired => ErrorKind::SessionExpired,
            Error::Unplayable(_) => ErrorKind::Unplayable,
            Error::PremiumRequired => ErrorKind::PremiumRequired,
            Error::Protocol(_) => ErrorKind::Protocol,
            Error::Rejected(_) => ErrorKind::Rejected,
            Error::Storage(_) => ErrorKind::Storage,
            Error::Other(_) => ErrorKind::Other,
        }
    }

    pub fn is_retryable(&self) -> bool {
        matches!(self, Error::Network(_))
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        // reqwest's Display can include the request URL, which may carry stream
        // signatures; keep only the class of failure.
        let what = if e.is_timeout() {
            "timeout"
        } else if e.is_connect() {
            "connection failed"
        } else if e.is_decode() {
            return Error::Protocol("undecodable response body".into());
        } else if e.is_status() {
            "bad status"
        } else {
            "request failed"
        };
        Error::Network(what.into())
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Protocol(format!("json: {e}"))
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Storage(e.to_string())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
