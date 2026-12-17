//! Filters for automatic import suggestions.

use std::path::{Path, PathBuf};

use figment::Error;
use globset::{GlobBuilder, GlobMatcher};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::source::Source;

/// Modules and exports eligible for completion.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Configuration {
    /// Dependency directory globs relative to this file.
    pub roots: Vec<String>,

    /// Allow matching suggestions. `[]` allows all.
    pub include: Vec<Selector>,

    /// Hide matches even when explicitly included.
    pub exclude: Vec<Selector>,

    #[serde(skip)]
    boundaries: Vec<(PathBuf, GlobMatcher)>,

    #[serde(skip)]
    inclusion: Vec<Filter>,

    #[serde(skip)]
    exclusion: Vec<Filter>,
}

/// Select a whole module or individual exports.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(untagged)]
pub enum Selector {
    /// Match a path and all its exports.
    Module(String),

    /// Require every supplied condition.
    Candidate(Candidate),
}

/// Specify at least one of `module`, `name` and `kind`.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    /// Path glob relative to this file.
    pub module: Option<String>,

    /// Exact, case-sensitive import name.
    pub name: Option<String>,

    /// Limit matches by declaration type.
    pub kind: Option<Kind>,
}

/// Binding introduced by the import.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Bind the result of `require`.
    Module,

    /// Bind a property of the returned value.
    Member,

    /// Forward an exported type alias.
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

    /// A match must pass inclusion and avoid all exclusions.
    #[must_use]
    pub fn can_import(&self, path: &Path, kind: Kind, name: &str) -> bool {
        let matches = |filter: &Filter| {
            filter.is_in_scope(path, kind)
                && filter
                    .name
                    .as_deref()
                    .is_none_or(|expected| expected == name)
        };

        (self.inclusion.is_empty() || self.inclusion.iter().any(matches))
            && !self.exclusion.iter().any(matches)
    }

    /// Check for possible suggestions before inspecting exports. Name-only exclusions cannot rule
    /// out a module.
    #[must_use]
    pub fn can_discover_exports(&self, path: &Path) -> bool {
        [Kind::Member, Kind::Type].into_iter().any(|kind| {
            (self.inclusion.is_empty()
                || self
                    .inclusion
                    .iter()
                    .any(|filter| filter.is_in_scope(path, kind)))
                && !self
                    .exclusion
                    .iter()
                    .any(|filter| filter.name.is_none() && filter.is_in_scope(path, kind))
        })
    }

    /// Outermost dependency root containing the module.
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
    fn is_in_scope(&self, path: &Path, kind: Kind) -> bool {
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
