use std::{error, io, iter, ops::Range, path::PathBuf};

/// Failure to read a project.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file or folder is inaccessible.
    #[error("Could not read `{}`.", path.display())]
    Filesystem {
        /// Inaccessible path.
        path: PathBuf,

        /// Cause reported by the operating system.
        source: io::Error,
    },

    /// A path cannot be used.
    #[error("Cannot use `{}`. {reason}", path.display())]
    Path {
        /// Rejected path.
        path: PathBuf,

        /// What the path should have been.
        reason: &'static str,
    },

    /// A data file cannot be used as a module.
    #[error("Could not read `{}` as a module. {reason}", path.display())]
    Data {
        /// Data file.
        path: PathBuf,

        /// What is wrong with it.
        reason: String,
    },

    /// A path pattern is malformed.
    #[error("Could not read this path pattern.")]
    Pattern(#[from] globset::Error),
}

/// What a mistake affects.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    /// Settings in `instar.toml`, or given at launch.
    Settings,

    /// Settings that Luau defines, in `.luaurc` or `.config.luau`.
    Luau,

    /// Instances of a Rojo project or sourcemap.
    Instances,

    /// Custom declarations.
    Declarations,
}

/// Mistake in a file that describes a project. The last valid contents stay in use.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Problem {
    /// What the mistake affects.
    pub origin: Origin,

    /// Described file, or nothing for a command-line override.
    pub path: Option<PathBuf>,

    /// Byte range in the file.
    pub range: Range<usize>,

    /// What is wrong.
    pub message: String,
}

/// Returns the messages of an error and of everything that caused it, one per line.
#[must_use]
pub fn causes(error: &(dyn error::Error + 'static)) -> String {
    iter::successors(Some(error), |&error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}
