//! Automatic import discovery boundaries and filters.

use std::path::{Path, PathBuf};

use figment::Error;
use globset::{GlobBuilder, GlobMatcher};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::source::Source;

/// Project-owned automatic import discovery policy.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Configuration {
    /// Dependency directory globs relative to their defining configuration file.
    pub roots: Vec<String>,

    /// Allowed auto-import candidates; an empty list allows all candidates.
    pub include: Vec<Selector>,

    /// Excluded auto-import candidates, taking precedence over inclusions.
    pub exclude: Vec<Selector>,

    #[serde(skip)]
    boundaries: Vec<(PathBuf, GlobMatcher)>,

    #[serde(skip)]
    inclusion: Vec<Filter>,

    #[serde(skip)]
    exclusion: Vec<Filter>,
}

/// A module glob or a selector for individual auto-import candidates.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(untagged)]
pub enum Selector {
    /// Match all candidates from modules matching this glob.
    Module(String),

    /// Match candidates that satisfy every supplied field.
    Candidate(Candidate),
}

/// Conditions for a module-backed auto-import candidate.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    /// Module path glob relative to the defining configuration file.
    pub module: Option<String>,

    /// Exact, case-sensitive candidate name.
    pub name: Option<String>,

    /// Auto-import candidate kind.
    pub kind: Option<Kind>,
}

/// The declaration that a module-backed auto-import introduces.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A binding for the whole module.
    Module,

    /// A binding for a runtime export.
    Member,

    /// An exported type alias.
    Type,
}

#[derive(Clone, Debug)]
struct Filter {
    module: Option<(PathBuf, GlobMatcher)>,
    name: Option<String>,
    kind: Option<Kind>,
}

impl Configuration {
    pub(super) fn resolve(&mut self, source: &Source<'_>, base: &Path) -> Result<(), Box<Error>> {
        self.boundaries = patterns(&self.roots, &source.field("roots"), base, true)?;
        self.inclusion = filters(&self.include, &source.field("include"), base)?;
        self.exclusion = filters(&self.exclude, &source.field("exclude"), base)?;

        Ok(())
    }

    /// Return whether the filters allow this auto-import candidate.
    #[must_use]
    pub fn can_import(&self, path: &Path, kind: Kind, name: &str) -> bool {
        let matches = |filter: &Filter| {
            filter.matches_scope(path, kind)
                && filter
                    .name
                    .as_deref()
                    .is_none_or(|expected| expected == name)
        };

        (self.inclusion.is_empty() || self.inclusion.iter().any(matches))
            && !self.exclusion.iter().any(matches)
    }

    /// Return whether any member or type could be suggested before inspecting the module.
    #[must_use]
    pub fn can_discover_exports(&self, path: &Path) -> bool {
        [Kind::Member, Kind::Type].into_iter().any(|kind| {
            (self.inclusion.is_empty()
                || self
                    .inclusion
                    .iter()
                    .any(|filter| filter.matches_scope(path, kind)))
                && !self
                    .exclusion
                    .iter()
                    .any(|filter| filter.name.is_none() && filter.matches_scope(path, kind))
        })
    }

    /// Return the outermost configured dependency root containing a module.
    #[must_use]
    pub fn dependency_root<'path>(&self, path: &'path Path) -> Option<&'path Path> {
        path.parent()?
            .ancestors()
            .filter(|directory| {
                self.boundaries.iter().any(|(base, pattern)| {
                    directory.strip_prefix(base).is_ok_and(|relative| {
                        let relative = if relative.as_os_str().is_empty() {
                            Path::new(".")
                        } else {
                            relative
                        };

                        pattern.is_match(relative)
                    })
                })
            })
            .last()
    }
}

impl Filter {
    fn matches_scope(&self, path: &Path, kind: Kind) -> bool {
        self.kind.is_none_or(|expected| expected == kind)
            && self.module.as_ref().is_none_or(|(directory, pattern)| {
                let relative = path.strip_prefix(directory).unwrap_or(path);

                let relative = if relative.as_os_str().is_empty() {
                    Path::new(".")
                } else {
                    relative
                };

                pattern.is_match(relative)
            })
    }
}

fn filters(
    values: &[Selector],
    source: &Source<'_>,
    base: &Path,
) -> Result<Vec<Filter>, Box<Error>> {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let field = source.field(&index.to_string());

            let (module, name, kind) = match value {
                Selector::Module(module) => {
                    (Some(pattern(module, &field, base, false)?), None, None)
                }

                Selector::Candidate(candidate) => {
                    if candidate.module.is_none()
                        && candidate.name.is_none()
                        && candidate.kind.is_none()
                    {
                        return Err(
                            field.error("Import selectors must specify a module, name, or kind.")
                        );
                    }

                    if candidate
                        .name
                        .as_deref()
                        .is_some_and(|name| name.is_empty() || name.contains('\0'))
                    {
                        return Err(field.field("name").error(
                            "Import names must be nonempty and contain no null characters.",
                        ));
                    }

                    let module = candidate
                        .module
                        .as_deref()
                        .map(|module| pattern(module, &field.field("module"), base, false))
                        .transpose()?;

                    (module, candidate.name.clone(), candidate.kind)
                }
            };

            Ok(Filter { module, name, kind })
        })
        .collect()
}

fn patterns(
    values: &[String],
    source: &Source<'_>,
    base: &Path,
    literal_separator: bool,
) -> Result<Vec<(PathBuf, GlobMatcher)>, Box<Error>> {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            pattern(
                value,
                &source.field(&index.to_string()),
                base,
                literal_separator,
            )
        })
        .collect()
}

fn pattern(
    value: &str,
    source: &Source<'_>,
    base: &Path,
    literal_separator: bool,
) -> Result<(PathBuf, GlobMatcher), Box<Error>> {
    if value.is_empty() || value.contains('\0') {
        return Err(
            source.error("Import patterns must be nonempty and contain no null characters.")
        );
    }

    let pattern = GlobBuilder::new(value)
        .literal_separator(literal_separator)
        .build()
        .map_err(|error| source.error(error.to_string()))?;

    Ok((source.base(base).to_owned(), pattern.compile_matcher()))
}
