use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
};

use globset::{Glob, GlobBuilder, GlobMatcher, escape};
use ignore::WalkBuilder;

use super::{Error, Workspace, paths, process};
use crate::settings::{Configuration, Patterns};

/// Select file patterns for an operation.
#[derive(Copy, Clone)]
pub enum Purpose {
    /// Use `[check]` for type checking.
    Check,

    /// Use `[format]` for source rewrites.
    Format,

    /// Use `[lint]` for rule checks.
    Lint,

    /// Apply `[index]` even to explicit files and include overlays.
    Index,
}

/// Symlink policy for explicit inputs.
#[derive(Copy, Clone)]
pub enum Access {
    /// Allow explicit symlinks for reading.
    Read,

    /// Reject symlink destinations.
    Write,
}

/// Operations selected for a workspace diagnostic pass.
#[derive(Clone, Copy)]
pub struct Diagnostics {
    /// Include this module in type checking.
    pub check: bool,

    /// Include this module in linting.
    pub lint: bool,
}

pub(super) struct Selection<'configuration> {
    include: Option<&'configuration Patterns>,
    exclude: Option<&'configuration Patterns>,
}

impl<'configuration> Selection<'configuration> {
    pub(super) fn new(configuration: &'configuration Configuration, purpose: Purpose) -> Self {
        let (include, exclude) = match purpose {
            Purpose::Check => (&configuration.check.include, &configuration.check.exclude),
            Purpose::Format => (&configuration.format.include, &configuration.format.exclude),
            Purpose::Lint => (&configuration.lint.include, &configuration.lint.exclude),
            Purpose::Index => (&configuration.index.include, &configuration.index.exclude),
        };

        Self {
            include: include.as_ref().or(configuration.include.as_ref()),
            exclude: exclude.as_ref().or(configuration.exclude.as_ref()),
        }
    }

    fn is_match(&self, path: &Path) -> bool {
        self.include
            .is_none_or(|include| include.is_match(path, true))
            && !self.is_excluded(path)
    }

    pub(super) fn is_excluded(&self, path: &Path) -> bool {
        self.exclude
            .is_some_and(|exclude| exclude.is_match(path, false))
    }
}

impl Workspace {
    /// Map sorted, unique modules to their first canonical input. No inputs means the workspace
    /// root.
    ///
    /// Explicit files bypass filters except for indexing. Directories and globs inherit shared
    /// patterns unless overridden. Traversal skips symlinks.
    ///
    /// # Errors
    /// Invalid patterns, inaccessible inputs, unsupported files or explicit symlink destinations.
    pub fn select(
        &self,
        inputs: &[PathBuf],
        purpose: Purpose,
        access: Access,
    ) -> Result<BTreeMap<String, PathBuf>, Error> {
        select(self, inputs, purpose, access)
    }

    /// Select check and lint inputs together, preserving their separate filters.
    ///
    /// # Errors
    /// Inaccessible paths, invalid settings, or interrupted traversal.
    pub fn diagnostics(&self) -> Result<BTreeMap<String, Diagnostics>, Error> {
        let mut modules = BTreeMap::new();

        visit(self, &self.root, None, |path| {
            let filter = self.filter(path)?;
            let check = Selection::new(&filter.configuration, Purpose::Check).is_match(path);
            let lint = Selection::new(&filter.configuration, Purpose::Lint).is_match(path);

            if check || lint {
                modules.insert(paths::text(path)?, Diagnostics { check, lint });
            }

            Ok(())
        })?;

        Ok(modules)
    }

    /// Test exclusions independently of inclusion patterns.
    ///
    /// # Errors
    /// Inaccessible settings or invalid patterns.
    pub fn is_excluded(&self, module: &str, purpose: Purpose) -> Result<bool, Error> {
        let path = Path::new(module);

        Ok(Selection::new(&self.filter(path)?.configuration, purpose).is_excluded(path))
    }
}

pub(super) fn select(
    workspace: &Workspace,
    inputs: &[PathBuf],
    purpose: Purpose,
    access: Access,
) -> Result<BTreeMap<String, PathBuf>, Error> {
    let mut selected = BTreeMap::new();
    let cancellation = workspace.cancellation.borrow().clone();
    let is_cancelled = &|| cancellation.is_cancelled();
    process::interrupted(is_cancelled)?;

    if inputs.is_empty() {
        walk(workspace, &workspace.root, None, purpose, &mut selected)?;
    }

    for input in inputs {
        process::interrupted(is_cancelled)?;
        let path = workspace.root.join(input);
        let input = paths::text(input)?;

        let metadata = if cfg!(windows) && input.contains(['*', '?']) {
            None
        } else {
            paths::metadata(&path)?
        };

        if let Some(metadata) = metadata {
            if metadata.is_dir() {
                walk(
                    workspace,
                    &paths::canonical(&path)?,
                    None,
                    purpose,
                    &mut selected,
                )?;
            } else {
                if matches!(access, Access::Write)
                    && fs::symlink_metadata(&path)
                        .map_err(|source| Error::Filesystem {
                            path: path.clone(),
                            source,
                        })?
                        .file_type()
                        .is_symlink()
                {
                    return Err(Error::Path {
                        path,
                        reason: "Cannot write to a symbolic link.",
                    });
                }

                let module = workspace.module(&path)?;
                let input = PathBuf::from(&module);

                if !matches!(purpose, Purpose::Index) || is_selected(workspace, &input, purpose)? {
                    selected.entry(module).or_insert(input);
                }
            }
        } else {
            if !input.contains(['*', '?', '[', '{']) {
                if matches!((purpose, access), (Purpose::Index, Access::Read)) {
                    let module = paths::text(&paths::identity(&path)?)?;

                    if workspace.sources.borrow().contains_key(&module) {
                        let input = PathBuf::from(&module);

                        if is_selected(workspace, &input, purpose)? {
                            selected.entry(module).or_insert(input);
                        }

                        continue;
                    }
                }

                return Err(Error::Path {
                    path,
                    reason: "Input does not exist.",
                });
            }

            let matcher = pattern(&workspace.root, &input)?.compile_matcher();

            let prefix: PathBuf = Path::new(&input)
                .components()
                .take_while(|component| {
                    !component
                        .as_os_str()
                        .to_string_lossy()
                        .contains(['*', '?', '[', '{'])
                })
                .collect();

            let directory = workspace.root.join(prefix);

            if paths::metadata(&directory)?.is_some_and(|metadata| metadata.is_dir()) {
                walk(
                    workspace,
                    &paths::canonical(&directory)?,
                    Some(&matcher),
                    purpose,
                    &mut selected,
                )?;
            }
        }
    }

    Ok(selected)
}

fn visit(
    workspace: &Workspace,
    root: &Path,
    pattern: Option<&GlobMatcher>,
    mut accept: impl FnMut(&Path) -> Result<(), Error>,
) -> Result<(), Error> {
    let cancellation = workspace.cancellation.borrow().clone();
    let is_cancelled = &|| cancellation.is_cancelled();
    process::interrupted(is_cancelled)?;

    for entry in WalkBuilder::new(root).standard_filters(false).build() {
        process::interrupted(is_cancelled)?;
        let entry = entry.map_err(Error::Traversal)?;
        let path = entry.path();

        if entry.file_type().is_some_and(|kind| kind.is_file())
            && paths::is_source(path)
            && pattern.is_none_or(|pattern| pattern.is_match(path))
        {
            accept(path)?;
        }
    }

    Ok(())
}

fn walk(
    workspace: &Workspace,
    root: &Path,
    pattern: Option<&GlobMatcher>,
    purpose: Purpose,
    selected: &mut BTreeMap<String, PathBuf>,
) -> Result<(), Error> {
    visit(workspace, root, pattern, |path| {
        if is_selected(workspace, path, purpose)? {
            selected
                .entry(paths::text(path)?)
                .or_insert_with(|| root.to_owned());
        }

        Ok(())
    })?;

    if matches!(purpose, Purpose::Index) {
        let cancellation = workspace.cancellation.borrow().clone();
        let is_cancelled = &|| cancellation.is_cancelled();

        for module in workspace.sources.borrow().keys() {
            process::interrupted(is_cancelled)?;
            let path = Path::new(module);

            if path.starts_with(root)
                && pattern.is_none_or(|pattern| pattern.is_match(path))
                && is_selected(workspace, path, purpose)?
            {
                selected
                    .entry(module.clone())
                    .or_insert_with(|| root.to_owned());
            }
        }
    }

    Ok(())
}

fn is_selected(workspace: &Workspace, path: &Path, purpose: Purpose) -> Result<bool, Error> {
    Ok(Selection::new(&workspace.filter(path)?.configuration, purpose).is_match(path))
}

fn pattern(base: &Path, input: &str) -> Result<Glob, Error> {
    let path = Path::new(input);

    let mut prefix = if path.is_absolute() {
        PathBuf::new()
    } else {
        base.to_owned()
    };

    let mut components = path.components().peekable();

    while let Some(component) = components.next_if(|component| {
        !component
            .as_os_str()
            .to_string_lossy()
            .contains(['*', '?', '[', '{'])
    }) {
        match component {
            Component::ParentDir => {
                prefix.pop();
            }

            Component::CurDir => {}
            _ => prefix.push(component.as_os_str()),
        }
    }

    let remainder: PathBuf = components.collect();

    let pattern = if remainder.as_os_str().is_empty() {
        escape(&paths::text(&prefix)?)
    } else {
        paths::text(&Path::new(&escape(&paths::text(&prefix)?)).join(remainder))?
    };

    GlobBuilder::new(&pattern)
        .literal_separator(true)
        .build()
        .map_err(Error::Pattern)
}
