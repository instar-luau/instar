use std::{error::Error as Failure, fmt};

/// Failure preventing normal source diagnostics.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Host callback failed; retains its cause.
    #[error(transparent)]
    Host(HostError),

    /// A live frontend holds incompatible process-wide flags.
    #[error("Different Luau flag settings are already in use by another frontend.")]
    FlagsBusy,

    /// Luau failed or returned invalid data.
    #[error("{reason}")]
    Native {
        /// Explanation from Luau or bridge validation.
        reason: String,
    },
}

/// Failed host request and its original cause.
#[derive(Debug, thiserror::Error)]
#[error("Could not {operation} for module `{module}`.")]
pub struct HostError {
    /// Key passed to the failed callback.
    pub module: String,

    /// Lookup that triggered the error.
    pub operation: Operation,

    /// Original host error for downcasting.
    pub source: Box<dyn Failure + Send + Sync>,
}

/// Host request identified in an error.
#[derive(Copy, Clone, Debug, Eq, Hash, PartialEq)]
pub enum Operation {
    /// Read the module snapshot.
    Source,

    /// Follow `..` from a module.
    Parent,

    /// Look up one path component.
    Child,

    /// List possible path completions.
    Children,

    /// Resolve an `@` prefix.
    Alias,

    /// List visible alias prefixes.
    Aliases,

    /// Resolve inherited module settings.
    Configuration,

    /// Load named declarations and permissions.
    Environment,

    /// Read process-wide Luau settings.
    Flags,

    /// Load the tree for `script` and `game`.
    Hierarchy,
}

impl fmt::Display for Operation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Source => "read source",
            Self::Parent => "resolve parent",
            Self::Child => "resolve child",
            Self::Children => "list children",
            Self::Alias => "resolve alias",
            Self::Aliases => "list aliases",
            Self::Configuration => "resolve configuration",
            Self::Environment => "load environment",
            Self::Flags => "resolve flags",
            Self::Hierarchy => "load hierarchy",
        })
    }
}
