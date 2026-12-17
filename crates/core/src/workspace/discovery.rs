use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard},
};

use figment::Figment;
use instar_bridge::Language;

use super::{
    Error, Workspace,
    model::{Filter, Scope},
    paths,
};

use crate::settings::{defaults, layer, resolve};

const CONFIGURATIONS: [&str; 3] = ["instar.toml", ".luaurc", ".config.luau"];

/// Last valid settings and current errors shared by editor workers.
#[derive(Clone, Default)]
pub struct Layers(Arc<Mutex<BTreeMap<PathBuf, Layer>>>);

#[derive(Default)]
struct Layer {
    accepted: Option<Figment>,
    error: Option<String>,
    is_loaded: bool,
}

impl Layers {
    fn files(&self) -> MutexGuard<'_, BTreeMap<PathBuf, Layer>> {
        self.0
            .lock()
            .expect("Internal error: configuration mutex is poisoned.")
    }

    pub(super) fn fork(&self) -> Self {
        let files = self
            .files()
            .iter()
            .filter_map(|(path, layer)| {
                let accepted = layer.accepted.as_ref()?;

                path.is_file().then(|| {
                    (
                        path.clone(),
                        Layer {
                            accepted: Some(accepted.clone()),
                            ..Layer::default()
                        },
                    )
                })
            })
            .collect();

        Self(Arc::new(Mutex::new(files)))
    }

    /// Errors by file, including files still using previous settings.
    #[must_use]
    pub fn errors(&self) -> BTreeMap<PathBuf, String> {
        self.files()
            .iter()
            .filter_map(|(path, layer)| {
                layer
                    .error
                    .as_ref()
                    .map(|error| (path.clone(), error.clone()))
            })
            .collect()
    }
}

fn project(
    workspace: &Workspace,
    inherited: Figment,
    file: &Path,
    language: Option<Language>,
) -> Result<Scope, Error> {
    let Some(layers) = &workspace.layers else {
        return Scope::new(
            &workspace.root,
            layer(inherited, file),
            language,
            &workspace.overrides,
        );
    };

    let validate = |candidate: &Figment| {
        let merged = inherited.clone().merge(candidate.clone());

        let scope = Scope::new(
            &workspace.root,
            merged,
            language.clone(),
            &workspace.overrides,
        )?;

        instar_bridge::validate_flags(super::host::flags(&scope.configuration))
            .map_err(Error::Analysis)?;

        Ok(scope)
    };

    let mut files = layers.files();
    let entry = files.entry(file.to_owned()).or_default();

    if !entry.is_loaded {
        let candidate = layer(Figment::new(), file);

        match validate(&candidate) {
            Ok(scope) => {
                entry.accepted = Some(candidate);
                entry.is_loaded = true;

                return Ok(scope);
            }

            Err(Error::Configuration(error)) => {
                entry.error = Some(if error.path.is_empty() {
                    error.kind.to_string()
                } else {
                    format!("{}: {}", error.path.join("."), error.kind)
                });
            }

            Err(Error::Analysis(error)) => entry.error = Some(error.to_string()),
            Err(error) => return Err(error),
        }

        entry.is_loaded = true;
    }

    if let Some(accepted) = &entry.accepted {
        match validate(accepted) {
            Ok(scope) => return Ok(scope),
            Err(Error::Configuration(_) | Error::Analysis(_)) if entry.error.is_some() => {}
            Err(error) => return Err(error),
        }
    }

    Scope::new(&workspace.root, inherited, language, &workspace.overrides)
}

/// Watch candidates, including configuration files not yet created.
#[must_use]
pub fn configuration_files(root: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    let directories: Vec<_> = root.ancestors().collect();

    let mut paths: Vec<_> = directories
        .iter()
        .rev()
        .flat_map(|directory| CONFIGURATIONS[1..].iter().map(|name| directory.join(name)))
        .collect();

    if files.is_empty() {
        paths.extend(
            directories
                .iter()
                .rev()
                .map(|directory| directory.join(CONFIGURATIONS[0])),
        );
    } else {
        paths.extend(files.iter().map(|file| root.join(file)));
    }

    paths
}

/// Recognize `instar.toml`, Luau settings and `*.project.json` by name.
#[must_use]
pub fn is_configuration(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        CONFIGURATIONS.iter().any(|candidate| name == *candidate)
            || name
                .to_str()
                .is_some_and(|name| name.ends_with(".project.json"))
    })
}

pub(super) fn root(workspace: &Workspace, missing: &mut HashSet<PathBuf>) -> Result<Scope, Error> {
    let mut layers = Figment::new();
    let mut language = None;
    let mut prepared = None;
    let directories: Vec<_> = workspace.root.ancestors().collect();

    for directory in directories.into_iter().rev() {
        if let Some(loaded) = load_language(directory, language.as_ref())? {
            language = Some(loaded);
            prepared = None;
        } else if workspace.layers.is_some() {
            missing.extend(CONFIGURATIONS[1..].iter().map(|name| directory.join(name)));
        }

        if !workspace.files.is_empty() {
            continue;
        }

        let file = directory.join(CONFIGURATIONS[0]);

        if paths::metadata(&file)?.is_none() {
            if workspace.layers.is_some() {
                missing.insert(file);
            }
        } else if workspace.layers.is_some() {
            let scope = project(workspace, layers, &file, language.clone())?;
            layers = scope.layers.clone();
            prepared = Some(scope);
        } else {
            layers = layer(layers, &file);
        }
    }

    if let Some(scope) = prepared {
        return Ok(scope);
    }

    for file in &workspace.files {
        let path = workspace.root.join(file);

        let path = match (path.parent(), path.file_name()) {
            (Some(parent), Some(name)) if parent != workspace.root => {
                paths::canonical(parent)?.join(name)
            }

            _ => path,
        };

        layers = layer(layers, &path);
    }

    Scope::new(&workspace.root, layers, language, &workspace.overrides)
}

pub(super) fn directory(workspace: &Workspace, directory: &Path) -> Result<Rc<Scope>, Error> {
    let mut pending = Vec::new();
    let mut scope = None;

    for ancestor in directory.ancestors() {
        if let Some(existing) = workspace.scopes.borrow().get(ancestor) {
            scope = Some(Rc::clone(existing));
            break;
        }

        pending.push(ancestor);
    }

    if !pending.is_empty() {
        workspace.invalidate_inputs();
    }

    workspace
        .configuration_paths
        .borrow_mut()
        .extend(pending.iter().flat_map(|directory| {
            CONFIGURATIONS
                .iter()
                .filter(|name| workspace.files.is_empty() || **name != CONFIGURATIONS[0])
                .map(|name| directory.join(name))
        }));

    let mut scope = match scope {
        Some(scope) => scope,

        None => Rc::new(Scope::new(
            &workspace.root,
            if workspace.files.is_empty() {
                Figment::new()
            } else {
                workspace.root().layers.clone()
            },
            None,
            &workspace.overrides,
        )?),
    };

    for directory in pending.into_iter().rev() {
        let file = directory.join(CONFIGURATIONS[0]);
        let language = load_language(directory, scope.language.as_ref())?;
        let has_project = workspace.files.is_empty() && paths::metadata(&file)?.is_some();

        if has_project || language.is_some() {
            let language = language.or_else(|| scope.language.clone());

            scope = Rc::new(if has_project {
                project(workspace, scope.layers.clone(), &file, language)?
            } else {
                Scope::new(
                    &workspace.root,
                    scope.layers.clone(),
                    language,
                    &workspace.overrides,
                )?
            });
        }

        workspace
            .scopes
            .borrow_mut()
            .insert(directory.to_owned(), Rc::clone(&scope));
    }

    Ok(scope)
}

pub(super) fn filter(workspace: &Workspace, directory: &Path) -> Result<Rc<Filter>, Error> {
    let mut pending = Vec::new();
    let mut filter = None;

    for ancestor in directory.ancestors() {
        if let Some(existing) = workspace.filters.borrow().get(ancestor) {
            filter = Some(Rc::clone(existing));
            break;
        }

        pending.push(ancestor);
    }

    if workspace.files.is_empty() {
        workspace.configuration_paths.borrow_mut().extend(
            pending
                .iter()
                .map(|directory| directory.join(CONFIGURATIONS[0])),
        );
    }

    let mut filter = match filter {
        Some(filter) => filter,
        None if workspace.files.is_empty() => filtered(workspace, Figment::new())?,
        None => filtered(workspace, workspace.root().layers.clone())?,
    };

    for directory in pending.into_iter().rev() {
        let file = directory.join(CONFIGURATIONS[0]);

        if workspace.files.is_empty() && paths::metadata(&file)?.is_some() {
            filter = if workspace.layers.is_some() {
                let scope = project(workspace, filter.layers.clone(), &file, None)?;

                Rc::new(Filter {
                    layers: scope.layers,
                    configuration: scope.configuration,
                })
            } else {
                filtered(workspace, layer(filter.layers.clone(), &file))?
            };
        }

        workspace
            .filters
            .borrow_mut()
            .insert(directory.to_owned(), Rc::clone(&filter));
    }

    Ok(filter)
}

fn filtered(workspace: &Workspace, layers: Figment) -> Result<Rc<Filter>, Error> {
    let configuration = resolve(
        &workspace.root,
        defaults().merge(layers.clone()),
        &workspace.overrides,
    )
    .map_err(Error::Configuration)?;

    Ok(Rc::new(Filter {
        layers,
        configuration,
    }))
}

fn load_language(directory: &Path, previous: Option<&Language>) -> Result<Option<Language>, Error> {
    let json = directory.join(CONFIGURATIONS[1]);
    let executable = directory.join(CONFIGURATIONS[2]);
    let has_json = paths::metadata(&json)?.is_some();
    let has_executable = paths::metadata(&executable)?.is_some();

    if has_json && has_executable {
        return Err(Error::Path {
            path: directory.to_owned(),
            reason: "Both `.luaurc` and `.config.luau` exist.",
        });
    }

    if !has_json && !has_executable {
        return Ok(None);
    }

    let path = if has_executable { executable } else { json };

    let source = paths::read(&path)?;
    let name = paths::text(&path)?;

    let configuration = Language::parse(previous, &name, &source, has_executable)
        .map_err(|source| Error::Language { path, source })?;

    Ok(Some(configuration))
}
