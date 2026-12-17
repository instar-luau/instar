use std::ops::Range;

/// Syntax failure preventing a complete parse.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct Error {
    /// Original bytes to highlight.
    pub range: Range<usize>,

    /// Parser explanation for the highlighted span.
    pub message: String,
}
