use std::io;

/// Failure to generate types and documentation.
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

    /// The operating system refused to start the downloads.
    #[error("Could not start the downloads.")]
    Runtime(#[source] io::Error),

    /// An input is malformed.
    #[error("Could not read `{name}`. {message}")]
    Input {
        /// Name of the input.
        name: String,

        /// What is wrong with it.
        message: String,
    },

    /// Inputs do not fit together.
    #[error("{0}")]
    Mismatch(String),

    /// Luau could not list its own globals.
    #[error(transparent)]
    Types(#[from] instar_types::Error),

    /// The result does not load.
    #[error(transparent)]
    Assets(#[from] instar_assets::Error),
}

impl Error {
    pub(crate) fn input(name: impl Into<String>, error: &(impl ToString + ?Sized)) -> Self {
        Self::Input {
            name: name.into(),
            message: error.to_string(),
        }
    }
}
