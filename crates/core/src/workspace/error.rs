use std::{io, path::PathBuf, sync::Arc};

use crate::assets;

/// Project input, analysis or write failure.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Reading, inspecting or replacing a file failed.
    #[error("Could not access `{}`.", path.display())]
    Filesystem {
        /// File involved in the operation.
        path: PathBuf,
        /// Original I/O error.
        source: io::Error,
    },

    /// Caller interrupted the operation.
    #[error("Workspace operation cancelled.")]
    Cancelled,

    /// Async runtime failed to start.
    #[error("Could not start the workspace runtime.")]
    Runtime(#[source] io::Error),

    /// Required environment assets were unavailable.
    #[error(transparent)]
    Assets(assets::Error),

    /// Generator failed to start or produce usable output.
    #[error("Could not generate a sourcemap with `{executable}`.{details}")]
    Generate {
        /// Command expected to emit a map.
        executable: String,
        /// Process or stream error.
        source: io::Error,
        /// Additional generator diagnostics.
        details: String,
    },

    /// Generator output failed JSON decoding.
    #[error("Invalid sourcemap from `{executable}`.")]
    GeneratedData {
        /// Command that emitted the invalid map.
        executable: String,
        /// Decoder error for the generator output.
        source: serde_json::Error,
    },

    /// Failure shared by workers using one generator.
    #[error(transparent)]
    Generation(Arc<Self>),

    /// Directory scan ended prematurely.
    #[error("Could not traverse the workspace.")]
    Traversal(#[source] ignore::Error),

    /// Invalid file selection glob.
    #[error("Invalid glob in the file selection.")]
    Pattern(#[source] globset::Error),

    /// Invalid project file or CLI override.
    #[error("Could not load project settings.")]
    Configuration(#[source] Box<figment::Error>),

    /// Native configuration failed parsing or evaluation.
    #[error("Invalid language configuration `{}`.", path.display())]
    Language {
        /// Affected `.luaurc` or `.config.luau`.
        path: PathBuf,
        /// Luau's parse or evaluation error.
        source: instar_bridge::Error,
    },

    /// Luau environment or resolution failure.
    #[error("Luau could not load the environment or resolve a module.")]
    Analysis(#[source] instar_bridge::Error),

    /// Malformed project or environment JSON.
    #[error("Could not decode `{}` as JSON.", path.display())]
    Data {
        /// File containing invalid data.
        path: PathBuf,
        /// JSON error and location.
        source: serde_json::Error,
    },

    /// Data file cannot be represented in Luau.
    #[error("Invalid data module `{}`: {reason}", path.display())]
    Module {
        /// File requested by the importer.
        path: PathBuf,
        /// Parse or conversion failure.
        reason: String,
    },

    /// Unsupported input or destination.
    #[error("Cannot use `{}`. {reason}", path.display())]
    Path {
        /// Path rejected during validation.
        path: PathBuf,
        /// Unmet path requirement.
        reason: &'static str,
    },
}

impl From<assets::Error> for Error {
    fn from(error: assets::Error) -> Self {
        match error {
            assets::Error::Cancelled => Self::Cancelled,
            assets::Error::Filesystem { path, source } => Self::Filesystem { path, source },
            assets::Error::Runtime(source) => Self::Runtime(source),
            error => Self::Assets(error),
        }
    }
}
