use std::fmt;

#[derive(Debug)]
pub enum ApiError {
    MissingToken,
    Http(reqwest::Error),
    Status { status: u16, body: String },
    Json(serde_json::Error),
    Io(std::io::Error),
}

impl ApiError {
    /// Яндекс больше не принимает этот токен: нужен новый вход.
    pub fn is_signed_out(&self) -> bool {
        match self {
            Self::MissingToken => true,
            Self::Status { status: 401, .. } => true,
            Self::Status { status: 403, body } => body.to_lowercase().contains("session"),
            _ => false,
        }
    }

    pub fn is_no_rights(&self) -> bool {
        matches!(self, Self::Status { body, .. } if body.contains("no-rights"))
    }

    pub(crate) fn other(status: u16, body: impl Into<String>) -> Self {
        Self::Status { status, body: body.into() }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingToken => write!(f, "not signed in"),
            // В адресе запроса бывают подписи, им не место в сообщениях.
            Self::Http(e) if e.is_timeout() => write!(f, "http error: timed out"),
            Self::Http(e) if e.is_connect() => write!(f, "http error: could not connect"),
            Self::Http(e) => write!(f, "http error: {}", e.status().map_or("request failed".into(), |s| s.to_string())),
            Self::Status { status, body } => write!(f, "http status {status}: {}", body.chars().take(300).collect::<String>()),
            Self::Json(e) => write!(f, "json error: {e}"),
            Self::Io(e) => write!(f, "io error: {e}"),
        }
    }
}

impl std::error::Error for ApiError {}

impl From<reqwest::Error> for ApiError {
    fn from(e: reqwest::Error) -> Self {
        Self::Http(e)
    }
}
impl From<serde_json::Error> for ApiError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}
impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
