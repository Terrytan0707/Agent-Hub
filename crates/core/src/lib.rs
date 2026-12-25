pub mod catalog;
pub mod cli_manager;
pub mod config;
pub mod discovery;
pub mod drivers;
pub mod paths;
pub mod registry;
pub mod sync;
pub mod updater;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("IO error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("YAML error: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("TOML error: {0}")]
    Toml(String),
    #[error("HTTP error: {0}")]
    Http(String),
    #[error("Invalid input: {0}")]
    Invalid(String),
    #[error("Not found: {0}")]
    NotFound(String),
    #[error("Unsupported: {0}")]
    Unsupported(String),
    #[error("Command failed: {0}")]
    Command(String),
    #[error("Sync error: {0}")]
    Sync(String),
}

impl AppError {
    pub fn io(path: impl AsRef<std::path::Path>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.as_ref().display().to_string(),
            source,
        }
    }
}

impl serde::Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

pub type Result<T> = std::result::Result<T, AppError>;

/// Ensures the `~/.agent-hub` directory tree exists.
pub fn init_layout() -> Result<paths::HubPaths> {
    let hub = paths::HubPaths::resolve()?;
    hub.ensure_dirs()?;
    Ok(hub)
}
