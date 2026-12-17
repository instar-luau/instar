use std::{
    io,
    path::{Path, PathBuf},
};

use crate::format;

/// Failure to fetch, generate or publish assets.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Cache or output I/O failed.
    #[error("Could not access `{path}`.")]
    Filesystem {
        /// Affected local file.
        path: PathBuf,
        /// Original I/O error.
        source: io::Error,
    },

    /// Download runtime failed to start.
    #[error("Could not start the asset runtime.")]
    Runtime(#[source] io::Error),

    /// Upstream request failed.
    #[error("Could not download `{address}`.")]
    Download {
        /// Requested URL.
        address: String,
        /// Client, network or HTTP error.
        source: reqwest::Error,
    },

    /// Input did not match the expected JSON structure.
    #[error("Could not process `{input}` as JSON.")]
    Data {
        /// File or resource to inspect.
        input: String,
        /// Decoder error and location.
        source: serde_json::Error,
    },

    /// Asset data failed validation.
    #[error("Invalid asset input. {reason}")]
    Invalid {
        /// Violated input or output requirement.
        reason: String,
    },

    /// Luau could not supply builtin symbols.
    #[error(transparent)]
    Native(#[from] instar_bridge::Error),

    /// Formatter rejected a generated declaration.
    #[error(transparent)]
    Format(#[from] format::Error),

    /// Caller interrupted processing.
    #[error("Asset operation cancelled.")]
    Cancelled,
}

pub(super) fn filesystem(path: &Path, source: io::Error) -> Error {
    Error::Filesystem {
        path: path.to_owned(),
        source,
    }
}
