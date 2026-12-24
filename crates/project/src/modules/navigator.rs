use std::{collections::BTreeSet, path::Path, sync::Arc};

use super::{
    Classes, Import, Module, Suggestion,
    place::Place,
    reference::{Reference, Route, Step},
    usage::Usage,
};

use crate::{
    Error,
    disk::Disk,
    instances::Location,
    settings::{Levels, Luau},
};

const SEARCH_LIMIT: usize = 4096;

/// Finds the modules that a file refers to.
#[derive(Clone, Copy)]
pub struct Navigator<'project> {
    pub(crate) disk: &'project Disk,
    levels: &'project Levels,
}

enum Configuration {
    Absent,
    Invalid,
    Valid(Arc<Luau>),
}

impl<'project> Navigator<'project> {
    pub(crate) fn new(disk: &'project Disk, levels: &'project Levels) -> Self {
        Self { disk, levels }
    }

    pub(crate) fn usages(
        script: &Location,
        expressions: &[Vec<Step>],
        classes: &dyn Classes,
    ) -> Vec<Usage> {
        expressions
            .iter()
            .map(|steps| walk(script, steps, classes))
            .collect()
    }

    pub(crate) fn import(
        self,
        origin: &Module,
        reference: &Reference,
        classes: &dyn Classes,
    ) -> Result<Import, Error> {
        let module = match &reference.route {
            Some(Route::Path(path)) => self.module(origin, path)?,

            Some(Route::Instance(steps)) => origin.location.as_ref().and_then(|location| {
                let usage = walk(location, steps, classes);

                usage
                    .is_whole
                    .then(|| Place::Instance(location.with(usage.instance)).module())?
            }),

            None => None,
        };

        Ok(Import {
            range: reference.range.clone(),
            module,
        })
    }

    /// Returns the module that a path leads to.
    ///
    /// # Errors
    /// A file or folder on the way is inaccessible.
    pub fn module(self, origin: &Module, path: &str) -> Result<Option<Module>, Error> {
        Ok(self.place(origin, path)?.and_then(|place| place.module()))
    }

    /// Returns the names that a path ending in `/` could continue with, except inaccessible ones.
    ///
    /// # Errors
    /// A folder is inaccessible.
    pub fn suggestions(self, origin: &Module, path: &str) -> Result<Vec<Suggestion>, Error> {
        let Some(place) = self.place(origin, path)? else {
            return Ok(Vec::new());
        };

        let mut suggestions = Vec::new();
        let mut budget = SEARCH_LIMIT;

        for name in place.children(self.disk)? {
            if name.starts_with('.') {
                continue;
            }

            let Ok(Some(child)) = place.child(self.disk, &name) else {
                continue;
            };

            let module = child.module().filter(|module| module != origin);

            if module.is_some() || self.has_modules(&child, origin, &mut budget) {
                suggestions.push(Suggestion { name, module });
            }
        }

        Ok(suggestions)
    }

    fn has_modules(self, place: &Place, origin: &Module, budget: &mut usize) -> bool {
        for name in place.children(self.disk).unwrap_or_default() {
            let Some(remaining) = budget.checked_sub(1) else {
                return false;
            };

            *budget = remaining;

            if name.starts_with('.') {
                continue;
            }

            let Ok(Some(child)) = place.child(self.disk, &name) else {
                continue;
            };

            if child.module().is_some_and(|module| module != *origin)
                || self.has_modules(&child, origin, budget)
            {
                return true;
            }
        }

        false
    }

    /// Returns the names that can follow `@` at the start of a path, except `self`.
    ///
    /// # Errors
    /// Settings are inaccessible.
    pub fn aliases(self, origin: &Module) -> Result<BTreeSet<String>, Error> {
        let Some(location) = &origin.location else {
            let settings = self.levels.settings(self.disk, outside(&origin.path))?;

            return Ok(settings.aliases.keys().cloned().collect());
        };

        let mut aliases = BTreeSet::new();

        if location.tree.game().is_some() {
            aliases.insert("game".to_owned());
        }

        for ancestor in location.tree.ancestors(location.instance) {
            if let Configuration::Valid(luau) = self.configuration(&location.with(ancestor))? {
                aliases.extend(luau.aliases.names().map(str::to_owned));
            }
        }

        Ok(aliases)
    }

    pub(crate) fn origin(origin: &Module) -> Place {
        match &origin.location {
            Some(location) => Place::Instance(location.clone()),
            None => Place::file(&origin.path),
        }
    }

    pub(crate) fn place(self, origin: &Module, path: &str) -> Result<Option<Place>, Error> {
        let path = path.replace('\\', "/");
        let start = Self::origin(origin);

        if let Some(path) = path.strip_prefix('@') {
            let (alias, rest) = path.split_once('/').unwrap_or((path, ""));

            let start = match alias.to_ascii_lowercase().as_str() {
                "self" => Some(start),
                alias => self.alias(origin, alias)?,
            };

            return self.follow(start, rest);
        }

        if path.starts_with("./") || path.starts_with("../") {
            return self.follow(start.parent(self.disk)?, &path);
        }

        Ok(None)
    }

    fn follow(self, mut place: Option<Place>, path: &str) -> Result<Option<Place>, Error> {
        for part in path.split('/') {
            let Some(current) = place else {
                return Ok(None);
            };

            place = match part {
                "" | "." => Some(current),
                ".." => current.parent(self.disk)?,
                name => current.child(self.disk, name)?,
            };
        }

        Ok(place)
    }

    pub(crate) fn alias(self, origin: &Module, alias: &str) -> Result<Option<Place>, Error> {
        if let Some(location) = &origin.location {
            return self.configured(location, alias);
        }

        let settings = self.levels.settings(self.disk, outside(&origin.path))?;

        let Some(target) = settings.aliases.get(alias) else {
            return Ok(None);
        };

        match self.disk.find_file(target)? {
            Some(source) => Ok(Some(Place::file(&source))),
            None => Place::find(self.disk, target),
        }
    }

    fn configured(self, origin: &Location, alias: &str) -> Result<Option<Place>, Error> {
        if alias == "game" {
            return Ok(origin
                .tree
                .game()
                .map(|game| Place::Instance(origin.with(game))));
        }

        for ancestor in origin.tree.ancestors(origin.instance) {
            let location = origin.with(ancestor);

            match self.configuration(&location)? {
                Configuration::Absent => {}
                Configuration::Invalid => return Ok(None),

                Configuration::Valid(luau) => {
                    if luau.aliases.get(alias).is_some() {
                        let depth = luau.aliases.names().count();

                        return self.defined(&location, &luau, alias, depth);
                    }
                }
            }
        }

        Ok(None)
    }

    fn defined(
        self,
        location: &Location,
        luau: &Luau,
        alias: &str,
        depth: usize,
    ) -> Result<Option<Place>, Error> {
        let Some(value) = luau.aliases.get(alias) else {
            return self.configured(location, alias);
        };

        if value.starts_with("./") || value.starts_with("../") {
            return self.follow(Some(Place::Instance(location.clone())), value);
        }

        let (Some(value), Some(depth)) = (value.strip_prefix('@'), depth.checked_sub(1)) else {
            return Ok(None);
        };

        let (alias, rest) = value.split_once('/').unwrap_or((value, ""));

        let start = match alias.to_ascii_lowercase().as_str() {
            "game" => self.configured(location, "game")?,
            alias => self.defined(location, luau, alias, depth)?,
        };

        self.follow(start, rest)
    }

    fn configuration(self, location: &Location) -> Result<Configuration, Error> {
        let instances = location.tree.instances();

        let mut configurations = location
            .get()
            .children
            .iter()
            .map(|child| &instances[*child])
            .filter(|child| child.name == ".config");

        let Some(configuration) = configurations.next() else {
            return Ok(Configuration::Absent);
        };

        if configurations.next().is_some() {
            return Ok(Configuration::Invalid);
        }

        let Some(source) = configuration
            .source
            .as_ref()
            .filter(|_| configuration.class == "ModuleScript")
        else {
            return Ok(Configuration::Absent);
        };

        Ok(self
            .levels
            .aliases(self.disk, source)?
            .map_or(Configuration::Invalid, Configuration::Valid))
    }
}

fn outside(source: &Path) -> &Path {
    let is_initial = source.file_stem().is_some_and(|stem| stem == "init");

    source
        .ancestors()
        .nth(if is_initial { 2 } else { 1 })
        .unwrap_or(source)
}

fn walk(script: &Location, steps: &[Step], classes: &dyn Classes) -> Usage {
    let mut instance = script.instance;

    for (depth, step) in steps.iter().enumerate() {
        let Some(next) = take(script, instance, step, classes) else {
            return Usage {
                instance,
                depth,
                is_whole: false,
            };
        };

        instance = next;
    }

    Usage {
        instance,
        depth: steps.len(),
        is_whole: true,
    }
}

fn take(script: &Location, current: usize, step: &Step, classes: &dyn Classes) -> Option<usize> {
    let tree = &script.tree;

    match step {
        Step::Game => tree.game(),
        Step::Workspace => tree.workspace(),
        Step::Script => Some(script.instance),
        Step::Parent => tree.instances()[current].parent,
        Step::Child(name) => tree.child(current, name),
        Step::Descendant(name) => tree.descendant(current, name),

        Step::Ancestor(name) => tree
            .ancestors(current)
            .find(|ancestor| tree.instances()[*ancestor].name == *name),

        Step::Service(class) => tree.service(class).filter(|_| tree.game() == Some(current)),

        Step::Member(name) => {
            let class = &tree.instances()[current].class;

            if !classes.has_member(class, name) {
                return tree.child(current, name);
            }

            tree.service(match (class.as_str(), name.as_str()) {
                ("DataModel", "Workspace" | "workspace") => "Workspace",
                ("DataModel", "lighting") => "Lighting",
                ("DataModel", "RunService") => "RunService",
                _ => return None,
            })
        }
    }
}
