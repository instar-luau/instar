use std::{
    borrow::Cow,
    ops::Range,
    sync::{Arc, OnceLock},
};

use line_index::LineIndex;

use vermis::{
    token::Span,
    tree::{NodeIndex, Tree},
};

use yoke::{Yoke, Yokeable};

use super::Names;

/// Problem that prevents a file from being understood.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error {
    /// Byte range in the whole text.
    pub range: Range<usize>,

    /// What is wrong with the range.
    pub message: Cow<'static, str>,
}

/// Type checking mode chosen by a comment such as `--!strict`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    /// Types are not checked.
    NoCheck,

    /// Only certain errors are reported.
    NonStrict,

    /// Every error is reported.
    Strict,
}

#[derive(Yokeable)]
struct Syntax<'text>(Tree<'text>);

struct Parsed {
    syntax: Yoke<Syntax<'static>, Arc<str>>,
    start: usize,
    lines: OnceLock<LineIndex>,
    names: OnceLock<Names>,
}

/// Text with its syntax tree. Clones share everything computed so far.
#[derive(Clone)]
pub struct File(Arc<Parsed>);

impl File {
    /// Parses text, keeping whatever syntax is valid.
    ///
    /// # Panics
    /// Panics if the text is 4 GiB or larger.
    #[must_use]
    pub fn new(text: impl Into<Arc<str>>) -> Self {
        let text = text.into();
        let start = code_start(&text);

        let syntax = Yoke::attach_to_cart(text, |text| {
            Syntax(vermis::parse(&text.as_bytes()[start..]))
        });

        Self(Arc::new(Parsed {
            syntax,
            start,
            lines: OnceLock::new(),
            names: OnceLock::new(),
        }))
    }

    /// Returns the whole text.
    #[must_use]
    pub fn text(&self) -> &Arc<str> {
        self.0.syntax.backing_cart()
    }

    /// Returns the syntax tree, whose spans count from [`Self::start`].
    #[must_use]
    pub fn tree(&self) -> &Tree<'_> {
        &self.0.syntax.get().0
    }

    /// Returns where code begins, after any byte order mark and `#!` line.
    #[must_use]
    pub fn start(&self) -> usize {
        self.0.start
    }

    /// Converts a span of the tree to a range of the whole text.
    #[must_use]
    pub fn range(&self, span: Span) -> Range<usize> {
        self.0.start + span.start..self.0.start + span.end
    }

    /// Returns a node's range in the whole text.
    #[must_use]
    pub fn node(&self, index: NodeIndex) -> Range<usize> {
        self.range(self.tree().node(index).span())
    }

    /// Returns the index that converts between byte offsets and positions in lines.
    #[must_use]
    pub fn lines(&self) -> &LineIndex {
        self.0.lines.get_or_init(|| LineIndex::new(self.text()))
    }

    /// Returns what every name refers to.
    #[must_use]
    pub fn names(&self) -> &Names {
        self.0.names.get_or_init(|| Names::new(self.tree()))
    }

    /// Returns syntax errors in the order they were found.
    pub fn errors(&self) -> impl ExactSizeIterator<Item = Error> {
        self.tree().diagnostics.iter().map(|diagnostic| Error {
            range: self.range(diagnostic.span),
            message: sentence(diagnostic.message).into(),
        })
    }

    /// Returns the text of each `--!` comment before the first token, without the marker.
    pub fn headers(&self) -> impl Iterator<Item = &str> {
        let tree = self.tree();
        let code = tree.tokens[0].span().start;

        tree.comments
            .iter()
            .take_while(move |comment| comment.span().start < code)
            .filter_map(|comment| self.text()[self.range(comment.span())].strip_prefix("--!"))
            .map(str::trim_end)
    }

    /// Returns the type checking mode that the file chooses for itself.
    #[must_use]
    pub fn mode(&self) -> Option<Mode> {
        self.headers().find_map(|header| match header {
            "nocheck" => Some(Mode::NoCheck),
            "nonstrict" => Some(Mode::NonStrict),
            "strict" => Some(Mode::Strict),
            _ => None,
        })
    }
}

fn sentence(message: &str) -> String {
    let mut sentence = message.to_owned();
    sentence[..1].make_ascii_uppercase();
    sentence.push('.');

    sentence
}

fn code_start(text: &str) -> usize {
    let code = text.trim_start_matches('\u{feff}');
    let mark = text.len() - code.len();

    if code.starts_with("#!") {
        mark + code.find('\n').map_or(code.len(), |end| end + 1)
    } else {
        mark
    }
}
