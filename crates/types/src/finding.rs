use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use instar_lint::Rule;
use instar_syntax::File;
use line_index::{LineCol, LineIndex};

use super::bridge::native::Report;

const SYNTAX_ERROR: i32 = 1014;

/// What kind of mistake a finding is.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Kind {
    /// Code that Luau cannot parse.
    Syntax,

    /// Mistake that Luau gives this number.
    Luau(i32),
}

/// Mistake in code that Luau found.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Finding {
    /// File with the mistake.
    pub path: PathBuf,

    /// First byte in the file, and the one after the last.
    pub start: usize,

    /// Byte after the last one.
    pub end: usize,

    /// What kind of mistake it is.
    pub kind: Kind,

    /// What is wrong.
    pub message: String,
}

impl Finding {
    /// Returns the byte range in the file.
    #[must_use]
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }
}

pub(crate) type Warnings = BTreeMap<PathBuf, BTreeSet<instar_lint::Report>>;

/// Result of a check.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Mistakes in files, sorted by place.
    pub findings: Vec<Finding>,

    /// Warnings by file, whether or not the linter finds them too.
    ///
    /// [`instar_lint::typed`] turns them into findings.
    pub warnings: Warnings,

    /// Files that could not be read, and count as missing where code imports them.
    pub failures: Vec<instar_project::Error>,

    /// Whether the check was stopped, which leaves findings out.
    pub is_cancelled: bool,
}

pub(crate) fn findings(
    reports: Vec<Report>,
    text: impl Fn(&Path) -> Option<Arc<str>>,
) -> (Vec<Finding>, Warnings) {
    let mut found = Vec::new();
    let mut warnings = Warnings::new();
    let mut indexes: HashMap<PathBuf, LineIndex> = HashMap::new();
    let mut broken: HashMap<PathBuf, bool> = HashMap::new();

    for report in reports {
        let path = PathBuf::from(report.path);

        if report.lint.is_empty()
            && report.code == SYNTAX_ERROR
            && *broken.entry(path.clone()).or_insert_with(|| {
                let mistakes = syntax(&path, text(&path).unwrap_or_default());
                let is_broken = !mistakes.is_empty();
                found.extend(mistakes);

                is_broken
            })
        {
            continue;
        }

        let index = indexes
            .entry(path.clone())
            .or_insert_with(|| LineIndex::new(text(&path).as_deref().unwrap_or_default()));

        let offset = |line, col| {
            index
                .offset(LineCol { line, col })
                .map_or_else(|| index.len().into(), usize::from)
        };

        let start = offset(report.start_line, report.start_column);
        let end = offset(report.end_line, report.end_column);
        let message = report.message;

        if let Some(rule) = Rule::from_luau(&report.lint) {
            warnings
                .entry(path)
                .or_default()
                .insert(instar_lint::Report {
                    start,
                    end,
                    rule,
                    message,
                });
        } else {
            found.push(Finding {
                path,
                start,
                end,
                kind: if report.code == SYNTAX_ERROR {
                    Kind::Syntax
                } else {
                    Kind::Luau(report.code)
                },
                message,
            });
        }
    }

    (found, warnings)
}

fn syntax(path: &Path, text: Arc<str>) -> Vec<Finding> {
    File::new(text)
        .errors()
        .map(|error| Finding {
            path: path.to_owned(),
            start: error.range.start,
            end: error.range.end,
            kind: Kind::Syntax,
            message: error.message.into_owned(),
        })
        .collect()
}
