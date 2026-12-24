use std::{borrow::Cow, ops::Range};

use vermis::tree::NodeIndex;

use super::Rule;

/// Code that breaks a rule.
#[derive(Clone, Debug)]
pub struct Finding {
    /// Broken rule.
    pub rule: Rule,

    /// Byte range in the whole text.
    pub range: Range<usize>,

    /// What is wrong with the range.
    pub message: Cow<'static, str>,

    pub(crate) node: NodeIndex,
}
