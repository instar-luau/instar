use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use globset::{Error, Glob, GlobMatcher, GlobSet, GlobSetBuilder};
use serde::Deserialize;

use super::manifest::Manifest;
use crate::memo::Shared;

const RULES: &[(&str, Kind)] = &[
    (".server.lua", Kind::ServerScript),
    (".server.luau", Kind::ServerScript),
    (".client.lua", Kind::ClientScript),
    (".client.luau", Kind::ClientScript),
    (".plugin.lua", Kind::PluginScript),
    (".plugin.luau", Kind::PluginScript),
    (".lua", Kind::ModuleScript),
    (".luau", Kind::ModuleScript),
    (".project.json", Kind::Project),
    (".project.jsonc", Kind::Project),
    (".model.json", Kind::JsonModel),
    (".model.jsonc", Kind::JsonModel),
    (".meta.json", Kind::Ignore),
    (".meta.jsonc", Kind::Ignore),
    (".json", Kind::Json),
    (".jsonc", Kind::Json),
    (".toml", Kind::Toml),
    (".csv", Kind::Csv),
    (".txt", Kind::Text),
    (".rbxmx", Kind::Rbxmx),
    (".rbxm", Kind::Rbxm),
    (".yml", Kind::Yaml),
    (".yaml", Kind::Yaml),
];

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Kind {
    Csv,
    JsonModel,
    Json,
    ServerScript,
    ClientScript,
    ModuleScript,
    PluginScript,
    LegacyClientScript,
    LegacyServerScript,
    RunContextServerScript,
    RunContextClientScript,
    Project,
    Rbxm,
    Rbxmx,
    Toml,
    Text,
    Yaml,
    Ignore,
}

#[derive(Clone)]
pub(crate) struct Rules {
    ignored: Vec<Ignored>,
    conversions: Arc<[Converter]>,
    pub(crate) has_legacy_scripts: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            ignored: Vec::new(),
            conversions: Arc::default(),
            has_legacy_scripts: true,
        }
    }
}

#[derive(Clone)]
struct Ignored {
    base: PathBuf,
    patterns: Arc<Patterns>,
}

struct Patterns {
    globs: GlobSet,
    negated: Vec<bool>,
}

impl Patterns {
    fn compile(patterns: &[String]) -> Result<Self, Error> {
        let mut globs = GlobSetBuilder::new();
        let mut negated = Vec::with_capacity(patterns.len());

        for pattern in patterns {
            let included = pattern.strip_prefix('!');
            negated.push(included.is_some());

            let pattern = included.unwrap_or_else(|| {
                if pattern.starts_with(r"\!") {
                    &pattern[1..]
                } else {
                    pattern
                }
            });

            globs.add(Glob::new(pattern)?);
        }

        Ok(Self {
            globs: globs.build()?,
            negated,
        })
    }
}

#[derive(Default)]
pub(crate) struct Compiled(Shared<Vec<String>, Result<Arc<Patterns>, Error>>);

impl Compiled {
    fn get(&self, patterns: &[String]) -> Result<Arc<Patterns>, Error> {
        self.0
            .get_or_insert(patterns, || Patterns::compile(patterns).map(Arc::new))
    }
}

struct Converter {
    base: PathBuf,
    pattern: GlobMatcher,
    exclude: Option<GlobMatcher>,
    kind: Kind,
    suffix: Option<String>,
}

impl Converter {
    fn is_match(&self, path: &Path) -> bool {
        path.strip_prefix(&self.base).is_ok_and(|path| {
            self.pattern.is_match(path)
                && !self
                    .exclude
                    .as_ref()
                    .is_some_and(|exclude| exclude.is_match(path))
        })
    }
}

impl Rules {
    pub(crate) fn nested(
        &self,
        base: &Path,
        manifest: &Manifest,
        compiled: &Compiled,
    ) -> Result<Self, Error> {
        let mut ignored = self.ignored.clone();

        if !manifest.ignored.is_empty() {
            ignored.push(Ignored {
                base: base.to_owned(),
                patterns: compiled.get(&manifest.ignored)?,
            });
        }

        let conversions = manifest
            .conversions
            .iter()
            .map(|conversion| {
                Ok(Converter {
                    base: base.to_owned(),
                    pattern: Glob::new(&conversion.pattern)?.compile_matcher(),
                    exclude: conversion
                        .exclude
                        .as_deref()
                        .map(|exclude| Glob::new(exclude).map(|glob| glob.compile_matcher()))
                        .transpose()?,
                    kind: conversion.kind,
                    suffix: conversion.suffix.clone(),
                })
            })
            .collect::<Result<_, Error>>()?;

        Ok(Self {
            ignored,
            conversions,
            has_legacy_scripts: manifest.has_legacy_scripts.unwrap_or(true),
        })
    }

    pub(crate) fn is_ignored(&self, path: &Path) -> bool {
        self.ignored
            .iter()
            .rev()
            .find_map(|ignored| {
                let path = path.strip_prefix(&ignored.base).ok()?;
                let last = ignored.patterns.globs.matches(path).pop()?;

                Some(!ignored.patterns.negated[last])
            })
            .unwrap_or(false)
    }

    pub(crate) fn classify<'name>(
        &self,
        path: &Path,
        name: &'name str,
    ) -> Option<(Kind, &'name str)> {
        let conversion = self
            .conversions
            .iter()
            .find(|conversion| conversion.is_match(path));

        if let Some(conversion) = conversion {
            let stem = match &conversion.suffix {
                Some(suffix) => name.strip_suffix(suffix.as_str()),

                None => name
                    .rsplit_once('.')
                    .map(|(stem, _)| stem)
                    .filter(|stem| !stem.is_empty()),
            };

            return Some((conversion.kind, stem.unwrap_or(name)));
        }

        classify(name)
    }
}

fn classify(name: &str) -> Option<(Kind, &str)> {
    RULES
        .iter()
        .find_map(|(suffix, kind)| Some((*kind, name.strip_suffix(suffix)?)))
}

fn kind(path: &Path) -> Option<Kind> {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(classify)
        .map(|(kind, _)| kind)
}

pub(crate) fn is_data(path: &Path) -> bool {
    matches!(kind(path), Some(Kind::Json | Kind::Toml | Kind::Yaml))
}

pub(crate) fn is_project(path: &Path) -> bool {
    matches!(kind(path), Some(Kind::Project))
}

pub(crate) fn is_input(path: &Path) -> bool {
    matches!(
        kind(path),
        Some(Kind::Project | Kind::JsonModel | Kind::Rbxm | Kind::Rbxmx | Kind::Ignore)
    )
}
