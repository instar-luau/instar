use std::{
    collections::{HashMap, hash_map::Entry},
    path::PathBuf,
    sync::Arc,
};

use cxx::{SharedPtr, UniquePtr};
use instar_project::{Location, Module, Project, Runtime, Settings, Tree, text};
use instar_syntax::Mode;
use rayon::ThreadPool;

use super::{
    Error, Monitor,
    bridge::native,
    environment::{Assets, Environment, Library},
    finding::{Finding, findings},
    graph::{Files, Graph, Unit},
};

const SPARE_ENVIRONMENTS: usize = 8;

struct Declared {
    environment: Environment,
    problems: Vec<Finding>,
    is_used: bool,
}

struct Planted {
    tree: Arc<Tree>,
    native: SharedPtr<native::Tree>,
    version: usize,
}

#[derive(Eq, PartialEq)]
struct Record {
    text: Arc<str>,
    environment: usize,

    place: Option<(usize, usize)>,

    mode: Mode,
    has_type_errors: bool,
    globals: Vec<String>,
    lints: Vec<String>,
    imports: Vec<native::Import>,
}

pub(crate) struct Session {
    program: UniquePtr<native::Program>,
    environments: Vec<Declared>,
    trees: HashMap<(usize, PathBuf), Planted>,
    versions: usize,
    records: HashMap<String, Record>,
}

impl Session {
    pub(crate) fn new(retains_types: bool) -> Result<Self, Error> {
        Ok(Self {
            program: native::program(retains_types)?,
            environments: Vec::new(),
            trees: HashMap::new(),
            versions: 0,
            records: HashMap::new(),
        })
    }

    pub(crate) fn is_crowded(&self) -> bool {
        let unused = self
            .environments
            .iter()
            .filter(|declared| !declared.is_used);

        unused.count() > SPARE_ENVIRONMENTS
    }

    pub(crate) fn update(
        &mut self,
        project: &Project,
        assets: &dyn Assets,
        graph: &Graph,
        files: &Files,
        groups: &[usize],
    ) -> Result<HashMap<usize, String>, Error> {
        let mut leaders: HashMap<usize, (String, &Unit)> = HashMap::new();

        for (position, group) in groups.iter().enumerate() {
            let Some(unit) = graph.unit(position) else {
                continue;
            };

            let name = name(&unit.module)?;

            match leaders.entry(*group) {
                Entry::Occupied(mut entry) if name < entry.get().0 => {
                    entry.insert((name, unit));
                }

                Entry::Occupied(_) => {}

                Entry::Vacant(entry) => {
                    entry.insert((name, unit));
                }
            }
        }

        let environments =
            self.declare(project, assets, leaders.values().map(|(_, unit)| *unit))?;

        self.plant(leaders.values().map(|(_, unit)| *unit), &environments)?;

        let mut records = HashMap::with_capacity(leaders.len());

        for (name, unit) in leaders.values() {
            let environment = environments[&key(unit)];

            let is_client = runtime(unit) == Runtime::Client;

            let imports = unit
                .imports
                .iter()
                .map(|(argument, target)| native::Import {
                    argument: *argument,

                    is_absent: is_client
                        && target
                            .and_then(|target| graph.unit(target))
                            .is_some_and(|target| runtime(target) == Runtime::Server),

                    module: target
                        .and_then(|target| leaders.get(&groups[target]))
                        .map_or_default(|(name, _)| name.clone()),
                })
                .collect();

            let place = unit.module.location.as_ref().map(|location| {
                let planted = self.planted(environment, location);

                (planted.version, location.instance)
            });

            let record = Record {
                text: Arc::clone(&files[&unit.module.path].text),
                environment,
                place,
                mode: unit.settings.lint.mode,
                has_type_errors: unit.settings.has_type_errors,
                globals: unit.settings.environment.globals.clone(),
                lints: unit.settings.lint.typed().map(str::to_owned).collect(),
                imports,
            };

            records.insert(name.clone(), record);
        }

        for name in self.records.keys() {
            if !records.contains_key(name) {
                self.program.pin_mut().remove(name);
            }
        }

        for (name, unit) in leaders.values() {
            let record = &records[name];

            if self.records.get(name) != Some(record) {
                self.insert(project, name, unit, record, files)?;
            }
        }

        self.records = records;

        Ok(groups
            .iter()
            .enumerate()
            .filter(|(position, _)| graph.unit(*position).is_some())
            .map(|(position, group)| (position, leaders[group].0.clone()))
            .collect())
    }

    fn declare<'graph>(
        &mut self,
        project: &Project,
        assets: &dyn Assets,
        units: impl Iterator<Item = &'graph Unit>,
    ) -> Result<HashMap<(*const Settings, bool), usize>, Error> {
        for declared in &mut self.environments {
            declared.is_used = false;
        }

        let mut positions = HashMap::new();

        for unit in units {
            let Entry::Vacant(entry) = positions.entry(key(unit)) else {
                continue;
            };

            let environment = Environment::read(project, &unit.settings, unit.is_roblox, assets)?;

            let known = self
                .environments
                .iter()
                .position(|declared| declared.environment == environment);

            let position = known.unwrap_or(self.environments.len());

            if known.is_none() {
                let reports = environment.declare(&mut self.program, &position.to_string())?;
                let (problems, _) = findings(reports, |path| environment.text(path));

                self.environments.push(Declared {
                    problems,
                    environment,
                    is_used: true,
                });
            }

            self.environments[position].is_used = true;
            entry.insert(position);
        }

        Ok(positions)
    }

    fn plant<'graph>(
        &mut self,
        units: impl Iterator<Item = &'graph Unit>,
        environments: &HashMap<(*const Settings, bool), usize>,
    ) -> Result<(), Error> {
        let mut trees = HashMap::new();

        for unit in units {
            if let Some(location) = &unit.module.location {
                trees.insert(
                    (environments[&key(unit)], location.tree.path()),
                    &location.tree,
                );
            }
        }

        self.trees
            .retain(|(environment, path), _| trees.contains_key(&(*environment, path.as_path())));

        for ((environment, path), tree) in trees {
            let key = (environment, path.to_owned());

            if let Some(planted) = self.trees.get_mut(&key)
                && (Arc::ptr_eq(&planted.tree, tree) || planted.tree == *tree)
            {
                planted.tree = Arc::clone(tree);

                continue;
            }

            let instances: Vec<_> = tree
                .instances()
                .iter()
                .map(|instance| native::Instance {
                    name: &instance.name,
                    class_name: &instance.class,
                    parent: instance.parent.unwrap_or_default(),
                })
                .collect();

            let native = self.program.plant(&environment.to_string(), &instances)?;

            self.versions += 1;

            self.trees.insert(
                key,
                Planted {
                    tree: Arc::clone(tree),
                    native,
                    version: self.versions,
                },
            );
        }

        Ok(())
    }

    fn planted(&self, environment: usize, location: &Location) -> &Planted {
        &self.trees[&(environment, location.tree.path().to_owned())]
    }

    fn insert(
        &mut self,
        project: &Project,
        name: &str,
        unit: &Unit,
        record: &Record,
        files: &Files,
    ) -> Result<(), Error> {
        let Module { path, location } = &unit.module;

        let tree = location.as_ref().map_or_else(SharedPtr::null, |location| {
            self.planted(record.environment, location).native.clone()
        });

        self.program.pin_mut().insert(
            &native::Module {
                name,
                path: &text(path)?,
                label: &text(path.strip_prefix(project.root()).unwrap_or(path))?,
                environment: &record.environment.to_string(),
                tree,

                instance: location.as_ref().map_or(0, |location| location.instance),

                is_script: location
                    .as_ref()
                    .is_some_and(|location| location.get().class != "ModuleScript"),

                runtime: match runtime(unit) {
                    Runtime::Shared => native::Runtime::Shared,
                    Runtime::Client => native::Runtime::Client,
                    Runtime::Server => native::Runtime::Server,
                },

                mode: match record.mode {
                    Mode::NoCheck => native::Mode::NoCheck,
                    Mode::NonStrict => native::Mode::NonStrict,
                    Mode::Strict => native::Mode::Strict,
                },

                has_type_errors: record.has_type_errors,
                globals: &record.globals,
                lints: &record.lints,
                imports: &record.imports,
            },
            &files[path].source,
        )?;

        Ok(())
    }

    pub(crate) fn check(
        &mut self,
        pool: &ThreadPool,
        names: &[String],
        monitor: &Monitor,
    ) -> Result<(), Error> {
        let queue = native::queue();

        pool.in_place_scope(|scope| {
            for _ in 0..pool.current_num_threads() {
                scope.spawn(|_| queue.work());
            }

            let result = self.program.pin_mut().check(names, &queue, &monitor.0);
            queue.close();

            result
        })?;

        Ok(())
    }

    pub(crate) fn is_outdated(&self, name: &str) -> bool {
        self.program.is_outdated(name)
    }

    pub(crate) fn problems(&self) -> Vec<Finding> {
        self.environments
            .iter()
            .filter(|declared| declared.is_used)
            .flat_map(|declared| declared.problems.iter().cloned())
            .collect()
    }

    pub(crate) fn libraries(&self, assets: &dyn Assets) -> Result<HashMap<String, Library>, Error> {
        let mut libraries = HashMap::new();

        for (position, declared) in self.environments.iter().enumerate() {
            if declared.is_used {
                libraries.extend(
                    declared
                        .environment
                        .libraries(&position.to_string(), assets)?,
                );
            }
        }

        Ok(libraries)
    }

    pub(crate) fn view(&self) -> Result<SharedPtr<native::View>, Error> {
        Ok(self.program.view()?)
    }

    pub(crate) fn reports(&mut self, names: &[String]) -> Result<Vec<native::Report>, Error> {
        Ok(self.program.pin_mut().reports(names)?)
    }
}

fn runtime(unit: &Unit) -> Runtime {
    unit.module
        .location
        .as_ref()
        .map_or(Runtime::Shared, Runtime::of)
}

fn key(unit: &Unit) -> (*const Settings, bool) {
    (Arc::as_ptr(&unit.settings), unit.is_roblox)
}

fn name(module: &Module) -> Result<String, Error> {
    let mut name = text(&module.path)?;

    if let Some(location) = &module.location {
        name.push('#');
        name.push_str(&location.instance.to_string());
        name.push('@');
        name.push_str(&text(location.tree.path())?);
    }

    Ok(name)
}
