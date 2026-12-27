use std::path::{Path, PathBuf};

use ignore::gitignore::Gitignore;

use super::{layer::Layer, patterns::Patterns};
use crate::verdict::Verdict;

/// What selected files are for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Purpose {
    /// Type checking.
    Check,

    /// Formatting.
    Format,

    /// Linting.
    Lint,

    /// Import suggestions, which ignored files are part of.
    Import,

    /// Finding uses, in every file of the project and everything it can import.
    Index,

    /// Workspace symbols and changes to other files, which ignored files are not part of.
    Own,
}

#[derive(Debug)]
struct Exclusion {
    base: PathBuf,
    file: Option<PathBuf>,
    patterns: Gitignore,
}

#[derive(Debug, Default)]
pub(crate) struct Selections {
    shared: Vec<Exclusion>,
    purposes: [Vec<Exclusion>; 4],
}

impl Selections {
    pub(crate) fn new<'layer>(layers: impl Iterator<Item = (&'layer Path, &'layer Layer)>) -> Self {
        let mut selections = Self::default();

        for (base, layer) in layers {
            let exclusion = |patterns: &Patterns| Exclusion {
                base: base.to_owned(),
                file: layer.file.clone(),
                patterns: patterns.0.clone(),
            };

            selections
                .shared
                .extend(layer.exclude.as_ref().map(exclusion));

            for (purpose, patterns) in [
                (Purpose::Check, &layer.check.exclude),
                (Purpose::Format, &layer.format.exclude),
                (Purpose::Lint, &layer.lint.exclude),
                (Purpose::Import, &layer.imports.exclude),
            ] {
                selections.purposes[purpose as usize].extend(patterns.as_ref().map(exclusion));
            }
        }

        selections
    }

    pub(crate) fn has_exceptions(&self) -> bool {
        self.purposes
            .iter()
            .flatten()
            .chain(&self.shared)
            .any(|exclusion| exclusion.patterns.num_whitelists() > 0)
    }

    pub(crate) fn status<'rules, Reason>(
        &'rules self,
        mut status: Status<Reason>,
        path: &Path,
        is_directory: bool,
        ignored: impl FnOnce() -> Option<Verdict<'rules>>,
        reason: impl Fn(Verdict<'_>) -> Reason,
    ) -> Status<Reason> {
        let own = decide(&self.shared, path, is_directory);
        let verdict = own.or_else(ignored);

        status.is_kept = verdict.is_some_and(|verdict| !verdict.is_ignored);

        if own.is_some() || status.shared.is_none() {
            status.shared = verdict.filter(|verdict| verdict.is_ignored).map(&reason);
        }

        for (decision, exclusions) in status.special.iter_mut().zip(&self.purposes) {
            if let Some(verdict) = decide(exclusions, path, is_directory) {
                *decision = if verdict.is_ignored {
                    Decision::Excluded(reason(verdict))
                } else {
                    Decision::Included
                };
            }
        }

        status
    }
}

fn decide<'rules>(
    exclusions: &'rules [Exclusion],
    path: &Path,
    is_directory: bool,
) -> Option<Verdict<'rules>> {
    exclusions.iter().rev().find_map(|exclusion| {
        let path = path.strip_prefix(&exclusion.base).unwrap_or(path);
        let verdict = Verdict::new(&exclusion.patterns.matched(path, is_directory))?;

        Some(Verdict {
            file: exclusion.file.as_deref(),
            ..verdict
        })
    })
}

#[derive(Clone, Copy, Debug)]
enum Decision<Reason> {
    Inherited,
    Included,
    Excluded(Reason),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Status<Reason = ()> {
    pub(crate) is_kept: bool,
    shared: Option<Reason>,
    special: [Decision<Reason>; 4],
}

impl<Reason> Default for Status<Reason> {
    fn default() -> Self {
        Self {
            is_kept: false,
            shared: None,
            special: [const { Decision::Inherited }; 4],
        }
    }
}

impl<Reason> Status<Reason> {
    pub(crate) fn is_ignored(&self) -> bool {
        self.shared.is_some()
    }

    pub(crate) fn allows(&self, purpose: Purpose) -> bool {
        self.reason(purpose).is_none()
    }

    pub(crate) fn reason(&self, purpose: Purpose) -> Option<&Reason> {
        let shared = self.shared.as_ref();

        match purpose {
            Purpose::Check | Purpose::Format | Purpose::Lint => {
                match &self.special[purpose as usize] {
                    Decision::Inherited => shared,
                    Decision::Included => None,
                    Decision::Excluded(reason) => Some(reason),
                }
            }

            Purpose::Import => match &self.special[purpose as usize] {
                Decision::Inherited | Decision::Included => None,
                Decision::Excluded(reason) => Some(reason),
            },

            Purpose::Index => shared.filter(|_| !self.allows(Purpose::Import)),
            Purpose::Own => shared,
        }
    }
}
