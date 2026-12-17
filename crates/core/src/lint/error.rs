use std::ops::Range;

/// Location and cause of rejected input or edits.
#[derive(Clone, Debug, thiserror::Error)]
#[error("{message}")]
pub struct Error {
    /// Source bytes to highlight.
    pub range: Range<usize>,

    /// Reason validation failed.
    pub message: String,
}

/// Input failure preventing lint results.
#[derive(Clone, Debug, thiserror::Error)]
pub enum Failure {
    /// Incomplete or malformed source.
    #[error(transparent)]
    Syntax(Error),

    /// Invalid suppression, such as an unknown rule.
    #[error(transparent)]
    Directive(Error),
}
