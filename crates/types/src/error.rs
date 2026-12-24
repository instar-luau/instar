use std::error;

/// Failure to check any types.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Luau failed or rejected the environment of the code.
    #[error("Could not check types. {0}")]
    Luau(#[from] cxx::Exception),

    /// Settings of code that runs together disagree.
    #[error("Use the same `flags` in every folder. Luau shares them between all code.")]
    Flags,

    /// What Roblox declares is unavailable.
    #[error("Could not load Roblox types.")]
    Roblox(#[source] Box<dyn error::Error + Send + Sync>),

    /// A file or setting is unavailable.
    #[error(transparent)]
    Project(#[from] instar_project::Error),
}
