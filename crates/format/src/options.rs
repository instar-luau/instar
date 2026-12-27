use std::num::NonZeroUsize;

use globset::GlobSet;

/// Characters that indent a line.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Indentation {
    /// One tab per level.
    #[default]
    Tabs,

    /// As many spaces per level as its width.
    Spaces,
}

/// Bytes that end a line.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LineEnding {
    /// `\n`.
    #[default]
    LineFeed,

    /// `\r\n`.
    CarriageReturnLineFeed,
}

impl LineEnding {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::LineFeed => "\n",
            Self::CarriageReturnLineFeed => "\r\n",
        }
    }
}

/// Delimiters of quoted strings.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Quotes {
    /// Double quotes, unless single quotes avoid escapes.
    #[default]
    Double,

    /// Single quotes, unless double quotes avoid escapes.
    Single,

    /// Whatever each string already uses.
    Preserve,
}

/// Order of neighbouring imports of the same kind.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Order {
    /// As written.
    #[default]
    Preserve,

    /// By path.
    Alphabetical,

    /// By group, then by path.
    Grouped,
}

/// Lines between import groups.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BlankLines {
    /// One blank line.
    #[default]
    BetweenGroups,

    /// Nothing.
    None,
}

/// Imports that belong together.
#[derive(Clone, Debug)]
pub enum Group {
    /// Paths starting with `@`.
    Alias,

    /// Paths starting with `./` or `../`.
    Relative,

    /// Every path.
    Other,

    /// Paths that match any of these patterns.
    Matching(GlobSet),
}

impl Group {
    pub(crate) fn contains(&self, path: &str) -> bool {
        match self {
            Self::Alias => path.starts_with('@'),
            Self::Relative => path.starts_with("./") || path.starts_with("../"),
            Self::Other => true,
            Self::Matching(patterns) => patterns.is_match(path),
        }
    }
}

/// How code is laid out.
#[derive(Clone, Debug)]
pub struct Options {
    /// Columns that a line should fit in.
    pub width: NonZeroUsize,

    /// What indents a line.
    pub indentation: Indentation,

    /// Columns per level of indentation.
    pub indent_width: NonZeroUsize,

    /// What ends a line.
    pub line_ending: LineEnding,

    /// What delimits a string.
    pub quotes: Quotes,

    /// How imports are sorted.
    pub order: Order,

    /// Import groups in order. Paths outside every group come last.
    pub groups: Vec<Group>,

    /// What separates import groups.
    pub blank_lines: BlankLines,
}

impl Options {
    /// Returns the text of one level of indentation.
    #[must_use]
    pub fn indent(&self) -> String {
        match self.indentation {
            Indentation::Tabs => "\t".to_owned(),
            Indentation::Spaces => " ".repeat(self.indent_width.get()),
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            width: NonZeroUsize::new(120).expect("nonzero width"),
            indentation: Indentation::default(),
            indent_width: NonZeroUsize::new(4).expect("nonzero width"),
            line_ending: LineEnding::default(),
            quotes: Quotes::default(),
            order: Order::default(),
            groups: vec![Group::Alias, Group::Relative, Group::Other],
            blank_lines: BlankLines::default(),
        }
    }
}
