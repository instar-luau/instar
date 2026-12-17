use std::ops::Range;

/// Distinguishes user input errors from formatter failures.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Kind {
    /// Invalid syntax or directives.
    Input,

    /// Rendering or preservation check failed.
    Internal,
}

/// Reason formatting was refused.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct Error {
    /// Determines whether to report a source diagnostic.
    pub kind: Kind,

    /// Original UTF-8 byte span.
    pub range: Range<usize>,

    /// Explanation for the highlighted span.
    pub message: String,
}

impl Error {
    pub(crate) fn input(range: Range<usize>, message: impl Into<String>) -> Self {
        Self {
            kind: Kind::Input,
            range,
            message: message.into(),
        }
    }

    pub(crate) fn internal(range: Range<usize>, message: impl Into<String>) -> Self {
        Self {
            kind: Kind::Internal,
            range,
            message: message.into(),
        }
    }
}
