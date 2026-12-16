use std::ops::Range;

use crate::{edit::Edit, settings::lint::Severity};

/// A configured finding and its validated correction proposals.
#[derive(Clone, Debug)]
pub struct Finding {
    /// Canonical lint rule name.
    pub rule: String,

    /// Configured diagnostic severity.
    pub severity: Severity,

    /// Half-open source byte range.
    pub range: Range<usize>,

    /// Human-readable diagnostic.
    pub message: String,

    /// Corrections, preferred first.
    pub fixes: Vec<Fix>,
}

/// A titled, source-guarded correction.
#[derive(Clone, Debug)]
pub struct Fix {
    /// Imperative description of the change.
    pub title: String,

    /// Source-guarded edits.
    pub edits: Vec<Edit>,

    /// Whether bulk fixing applies this correction.
    pub is_safe: bool,
}
