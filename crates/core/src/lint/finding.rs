use std::ops::Range;

use crate::{edit::Edit, settings::lint::Severity};

/// Rule violation with alternative fixes.
#[derive(Clone, Debug)]
pub struct Finding {
    /// Exact name for settings and suppressions.
    pub rule: String,

    /// Severity after project overrides.
    pub severity: Severity,

    /// Half-open source byte range.
    pub range: Range<usize>,

    /// Explanation for the highlighted span.
    pub message: String,

    /// Alternatives in preference order.
    pub fixes: Vec<Fix>,
}

/// One correction, possibly spanning several locations.
#[derive(Clone, Debug)]
pub struct Fix {
    /// Editor action label.
    pub title: String,

    /// Apply together after checking the original text.
    pub edits: Vec<Edit>,

    /// Eligible for automatic application by `lint --fix`.
    pub is_safe: bool,
}
