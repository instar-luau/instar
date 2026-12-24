use std::{io, path::PathBuf, sync::Arc};

/// Failure to provide what an environment declares.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file did not download.
    #[error("Could not download `{address}`.")]
    Download {
        /// Requested address.
        address: String,

        /// What went wrong.
        source: reqwest::Error,
    },

    /// A downloaded file is not text.
    #[error("Could not decode `{address}`.")]
    Encoding {
        /// Requested address.
        address: String,

        /// What went wrong.
        source: io::Error,
    },

    /// A file has unexpected contents.
    #[error("Could not read `{name}`.")]
    Malformed {
        /// Name or path of the file.
        name: String,

        /// What is wrong with it.
        source: serde_json::Error,
    },

    /// Files that describe the same classes disagree.
    #[error("The published Roblox types do not fit together. {0}")]
    Mismatch(String),

    /// A file in the cache is inaccessible.
    #[error("Could not access `{}`.", path.display())]
    Cache {
        /// File or folder in the cache.
        path: PathBuf,

        /// What went wrong.
        source: io::Error,
    },

    /// The operating system refused to start a download.
    #[error("Could not start a download.")]
    Runtime(#[source] io::Error),

    /// An earlier attempt failed a moment ago.
    #[error(transparent)]
    Earlier(Arc<Self>),

    /// A file or setting of the project is unavailable.
    #[error(transparent)]
    Project(#[from] instar_project::Error),
}
