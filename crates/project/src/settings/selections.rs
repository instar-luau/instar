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

    pub(crate) fn shared(&self, path: &Path, is_directory: bool) -> Option<Verdict<'_>> {
        decide(&self.shared, path, is_directory)
    }

    pub(crate) fn special(
        &self,
        purpose: Purpose,
        path: &Path,
        is_directory: bool,
    ) -> Option<Verdict<'_>> {
        decide(
            self.purposes.get(purpose as usize)?.as_slice(),
            path,
            is_directory,
        )
    }

    pub(crate) fn has_exceptions(&self) -> bool {
        self.purposes
            .iter()
            .flatten()
            .chain(&self.shared)
            .any(|exclusion| exclusion.patterns.num_whitelists() > 0)
    }

    pub(crate) fn status(
        &self,
        outer: Status,
        path: &Path,
        is_directory: bool,
        ignored: impl FnOnce() -> Option<bool>,
    ) -> Status {
        let own = self
            .shared(path, is_directory)
            .map(|verdict| verdict.is_ignored);

        let decision = own.or_else(ignored);
        let mut status = outer;
        status.is_kept = decision == Some(false);

        status.is_ignored = match own {
            Some(is_ignored) => is_ignored,
            None => outer.is_ignored || decision == Some(true),
        };

        for (choice, exclusions) in status.choices.iter_mut().zip(&self.purposes) {
            if let Some(verdict) = decide(exclusions, path, is_directory) {
                *choice = Some(verdict.is_ignored);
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

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Status {
    pub(crate) is_ignored: bool,
    pub(crate) is_kept: bool,
    choices: [Option<bool>; 4],
}

impl Status {
    pub(crate) fn allows(self, purpose: Purpose) -> bool {
        match purpose {
            Purpose::Check | Purpose::Format | Purpose::Lint => {
                !self.choices[purpose as usize].unwrap_or(self.is_ignored)
            }

            Purpose::Import => self.choices[purpose as usize] != Some(true),
            Purpose::Index => !self.is_ignored || self.allows(Purpose::Import),
            Purpose::Own => !self.is_ignored,
        }
    }
}
