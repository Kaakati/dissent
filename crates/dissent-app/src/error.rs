//! The crate's error. Most failures reach the person as text, so [`AppError::Message`] carries the sentence the UI shows
//! as it is; the other variants keep the source error for logs and matching.

use std::fmt::Display;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// A message for the person, written to be shown as it is.
    #[error("{0}")]
    Message(String),
    /// No engine runs: the profile is not open yet, or the engine is restarting.
    #[error("the engine is restarting, try again")]
    NoEngine,
    #[error(transparent)]
    Core(#[from] dissent_core::CoreError),
    #[error(transparent)]
    Identity(#[from] dissent_identity::IdentityError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl AppError {
    /// A message error from anything that displays.
    pub fn msg(e: impl Display) -> Self {
        AppError::Message(e.to_string())
    }
}

impl From<String> for AppError {
    fn from(text: String) -> Self {
        AppError::Message(text)
    }
}

impl From<&str> for AppError {
    fn from(text: &str) -> Self {
        AppError::Message(text.to_string())
    }
}

pub type Result<T> = std::result::Result<T, AppError>;

/// Parses an id the person or a link gave, naming what it was in the error.
pub fn parse<T: std::str::FromStr>(what: &str, s: &str) -> Result<T>
where
    T::Err: Display,
{
    s.parse().map_err(|e| AppError::Message(format!("invalid {what}: {e}")))
}

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> Result<u64> {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(AppError::msg)?;
    u64::try_from(d.as_millis()).map_err(AppError::msg)
}
