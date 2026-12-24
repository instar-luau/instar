use std::path::Path;

use ignore::{Match, gitignore::Glob};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Verdict<'rules> {
    pub(crate) is_ignored: bool,
    pub(crate) pattern: &'rules str,
    pub(crate) file: Option<&'rules Path>,
}

impl<'rules> Verdict<'rules> {
    pub(crate) fn new(found: &Match<&'rules Glob>) -> Option<Self> {
        let (is_ignored, glob) = match found {
            Match::Ignore(glob) => (true, glob),
            Match::Whitelist(glob) => (false, glob),
            Match::None => return None,
        };

        Some(Self {
            is_ignored,
            pattern: glob.original(),
            file: glob.from(),
        })
    }
}
