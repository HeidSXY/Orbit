use thiserror::Error;

#[derive(Error, Debug)]
pub enum OrbitError {
    #[error("CDP connection failed: {0}")]
    ConnectionFailed(String),

    #[error("CDP target not found: {0}")]
    TargetNotFound(String),

    #[error("CDP command failed: {0}")]
    CommandFailed(String),

    #[error("Frame not found: {0}")]
    FrameNotFound(String),

    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("WebSocket error: {0}")]
    WebSocket(String),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("URL parse error: {0}")]
    UrlParse(#[from] url::ParseError),

    #[error("Not connected")]
    NotConnected,

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}
