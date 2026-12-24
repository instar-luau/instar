use std::{collections::BTreeSet, fmt::Write as _, path::Path};

use instar_syntax::quoted;

use super::{Classes, Module, navigator::Navigator, place::Place, runtime::Runtime};
use crate::{Error, instances::Location};

/// Ways to refer to other modules from a file.
pub struct Routes<'project> {
    navigator: Navigator<'project>,
    origins: Vec<Origin>,
}

struct Origin {
    module: Module,
    starts: Vec<(String, Place)>,
}

impl<'project> Routes<'project> {
    pub(crate) fn new(navigator: Navigator<'project>, modules: Vec<Module>) -> Result<Self, Error> {
        let origins = modules
            .into_iter()
            .map(|module| {
                let starts = starts(navigator, &module)?;

                Ok(Origin { module, starts })
            })
            .collect::<Result<_, Error>>()?;

        Ok(Self { navigator, origins })
    }

    /// Returns the shortest path to a module, the first by name among equally long ones.
    ///
    /// Paths such as `./` that do not name the module come last.
    ///
    /// # Errors
    /// A file or folder is inaccessible.
    pub fn path(&self, target: &Path) -> Result<Option<String>, Error> {
        let mut candidates = BTreeSet::new();

        if let Some(origin) = self.origins.first().filter(|_| self.is_other(target)) {
            for target in targets(&origin.module, target) {
                candidates.extend(origin.starts.iter().filter_map(|(start, place)| {
                    let path = place.path_to(&target)?;

                    let path = match start.as_str() {
                        "." | ".." => format!("{start}/{path}"),
                        _ if path.is_empty() => start.clone(),
                        _ => format!("{start}/{path}"),
                    };

                    Some((path.ends_with('/'), path.len(), path))
                }));
            }
        }

        for (_, _, path) in candidates {
            if self.is_valid(&path, target)? {
                return Ok(Some(path));
            }
        }

        Ok(None)
    }

    fn is_other(&self, target: &Path) -> bool {
        self.origins
            .iter()
            .all(|origin| origin.module.path != target)
    }

    fn is_valid(&self, path: &str, target: &Path) -> Result<bool, Error> {
        for origin in &self.origins {
            let found = self.navigator.module(&origin.module, path)?;

            if found.is_none_or(|found| found.path != target) {
                return Ok(false);
            }
        }

        Ok(true)
    }

    /// Returns an expression such as `script.Parent.module` that works for every script.
    #[must_use]
    pub fn expression(&self, target: &Path, classes: &dyn Classes) -> Option<String> {
        if !self.is_other(target) {
            return None;
        }

        let mut candidates: Option<Vec<String>> = None;

        for origin in &self.origins {
            let script = origin.module.location.as_ref()?;

            let available: Vec<_> = [true, false]
                .into_iter()
                .filter_map(|is_relative| expression(script, target, is_relative, classes))
                .collect();

            candidates = Some(match candidates {
                Some(mut candidates) => {
                    candidates.retain(|candidate| available.contains(candidate));

                    candidates
                }

                None => available,
            });
        }

        candidates?.into_iter().next()
    }

    /// Returns whether the scripts run on a side of the game that has a module.
    #[must_use]
    pub fn is_reachable(&self, target: &Path) -> bool {
        self.origins
            .iter()
            .filter_map(|origin| origin.module.location.as_ref())
            .all(|script| {
                let runtime = Runtime::of(script);

                script
                    .tree
                    .scripts(target)
                    .iter()
                    .all(|target| runtime.reaches(Runtime::of(&script.with(*target))))
            })
    }
}

fn starts(navigator: Navigator<'_>, module: &Module) -> Result<Vec<(String, Place)>, Error> {
    let origin = Navigator::origin(module);
    let mut starts = Vec::new();
    let mut start = ".".to_owned();
    let mut current = origin.parent(navigator.disk)?;

    while let Some(place) = current {
        current = place.parent(navigator.disk)?;
        starts.push((start.clone(), place));

        if start == "." {
            "..".clone_into(&mut start);
        } else {
            start.push_str("/..");
        }
    }

    starts.push(("@self".to_owned(), origin));

    for alias in navigator.aliases(module)? {
        if let Some(place) = navigator.alias(module, &alias)? {
            starts.push((format!("@{alias}"), place));
        }
    }

    Ok(starts)
}

fn targets(origin: &Module, target: &Path) -> Vec<Place> {
    match &origin.location {
        Some(script) => script
            .tree
            .scripts(target)
            .iter()
            .map(|target| Place::Instance(script.with(*target)))
            .collect(),

        None => vec![Place::file(target)],
    }
}

fn expression(
    script: &Location,
    target: &Path,
    is_relative: bool,
    classes: &dyn Classes,
) -> Option<String> {
    let tree = &script.tree;
    let instances = tree.instances();

    let mut targets = tree
        .scripts(target)
        .iter()
        .filter(|target| instances[**target].class == "ModuleScript");

    let mut current = *targets.next()?;

    if targets.next().is_some() {
        return None;
    }

    let ancestors: Vec<_> = [script.instance]
        .into_iter()
        .chain(tree.ancestors(script.instance))
        .filter(|ancestor| is_relative && instances[*ancestor].class != "DataModel")
        .collect();

    let mut names = Vec::new();

    let mut expression = loop {
        if let Some(distance) = ancestors.iter().position(|ancestor| *ancestor == current) {
            break format!("script{}", ".Parent".repeat(distance));
        }

        let Some(parent) = instances[current].parent else {
            break match instances[current].class.as_str() {
                "DataModel" => "game".to_owned(),
                "Workspace" => "workspace".to_owned(),
                _ => return None,
            };
        };

        names.push(current);
        current = parent;
    };

    for child in names.into_iter().rev() {
        let instance = &instances[child];

        let (method, name) = if expression == "game" && classes.is_service(&instance.class) {
            tree.service(&instance.class)?;

            ("GetService", &instance.class)
        } else {
            tree.child(instance.parent?, &instance.name)?;

            ("WaitForChild", &instance.name)
        };

        write!(expression, ":{method}({})", quoted(name)).expect("writing to a string failed");
    }

    Some(expression)
}
