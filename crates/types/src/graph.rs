use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    path::{Path, PathBuf},
    sync::Arc,
};

use cxx::SharedPtr;
use instar_project::{Classes, Import, Module, Project, Settings};
use rayon::prelude::*;

use super::{Error, Monitor, bridge::native, environment::Assets};

#[derive(Clone)]
pub(crate) struct Code {
    pub(crate) text: Arc<str>,
    pub(crate) source: SharedPtr<native::Source>,
    is_definition: bool,
}

pub(crate) type Files = HashMap<PathBuf, Code>;

pub(crate) struct Unit {
    pub(crate) module: Module,
    pub(crate) settings: Arc<Settings>,
    pub(crate) is_roblox: bool,

    pub(crate) imports: Vec<(usize, Option<usize>)>,
}

#[derive(Default)]
pub(crate) struct Graph {
    pub(crate) units: Vec<Option<Unit>>,

    pub(crate) roots: Vec<usize>,

    pub(crate) files: Files,
    pub(crate) failures: Vec<instar_project::Error>,
}

struct Visit {
    settings: Arc<Settings>,
    is_roblox: bool,
    imports: Vec<Import>,
}

struct Positions(HashMap<Module, usize>);

impl Positions {
    fn add(&mut self, module: Module, pending: &mut Vec<Module>) -> usize {
        let next = self.0.len();

        match self.0.entry(module) {
            Entry::Occupied(entry) => *entry.get(),

            Entry::Vacant(entry) => {
                pending.push(entry.key().clone());

                *entry.insert(next)
            }
        }
    }
}

impl Graph {
    pub(crate) fn new(
        project: &Project,
        assets: &dyn Assets,
        paths: &[PathBuf],
        kept: &[PathBuf],
        known: &Files,
        monitor: &Monitor,
    ) -> Result<Self, Error> {
        let mut graph = Self::default();
        let mut positions = Positions(HashMap::new());
        let mut pending = Vec::new();

        let roots: Vec<_> = paths.par_iter().map(|path| project.modules(path)).collect();

        for modules in roots {
            match modules {
                Ok(modules) => graph.roots.extend(
                    modules
                        .into_iter()
                        .map(|module| positions.add(module, &mut pending)),
                ),

                Err(error) => graph.failures.push(error),
            }
        }

        let kept: Vec<_> = kept
            .par_iter()
            .filter(|path| project.text(path).is_ok())
            .filter_map(|path| project.modules(path).ok())
            .collect();

        for module in kept.into_iter().flatten() {
            positions.add(module, &mut pending);
        }

        let mut unreadable = HashSet::new();

        while !pending.is_empty() && !monitor.is_cancelled() {
            graph.read(project, &pending, known, &mut unreadable)?;

            let visits: Vec<_> = pending
                .par_iter()
                .map(|module| {
                    graph
                        .files
                        .contains_key(&module.path)
                        .then(|| visit(project, assets, module))
                        .transpose()
                })
                .collect();

            let mut next = Vec::new();

            for (module, visit) in pending.into_iter().zip(visits) {
                let visit = visit.unwrap_or_else(|error| {
                    graph.failures.push(error);

                    None
                });

                graph.units.push(visit.map(|visit| {
                    Unit {
                        imports: visit
                            .imports
                            .into_iter()
                            .map(|import| {
                                let target =
                                    import.module.map(|module| positions.add(module, &mut next));

                                (import.range.start, target)
                            })
                            .collect(),

                        settings: visit.settings,
                        is_roblox: visit.is_roblox,
                        module,
                    }
                }));
            }

            pending = next;
        }

        Ok(graph)
    }

    pub(crate) fn unit(&self, position: usize) -> Option<&Unit> {
        self.units.get(position)?.as_ref()
    }

    pub(crate) fn chains(&self, files: &Files) -> Vec<usize> {
        let mut chains = vec![None; self.units.len()];

        for position in 0..self.units.len() {
            self.chain(position, files, &mut chains);
        }

        chains.into_iter().map(Option::unwrap_or_default).collect()
    }

    fn chain(&self, position: usize, files: &Files, chains: &mut [Option<usize>]) -> usize {
        if let Some(chain) = chains[position] {
            return chain;
        }

        chains[position] = Some(0);

        let chain = self.unit(position).map_or(0, |unit| {
            let imported = unit.imports.iter().filter_map(|(_, target)| *target);

            files[&unit.module.path].text.len()
                + imported
                    .map(|target| self.chain(target, files, chains))
                    .max()
                    .unwrap_or(0)
        });

        chains[position] = Some(chain);

        chain
    }

    fn read(
        &mut self,
        project: &Project,
        modules: &[Module],
        known: &Files,
        unreadable: &mut HashSet<PathBuf>,
    ) -> Result<(), Error> {
        let paths: HashSet<&Path> = modules
            .iter()
            .map(|module| module.path.as_path())
            .filter(|path| !self.files.contains_key(*path) && !unreadable.contains(*path))
            .collect();

        let files: Vec<_> = paths
            .into_par_iter()
            .map(|path| (path, read(project, path, known)))
            .collect();

        for (path, file) in files {
            match file {
                Ok(code) => {
                    self.files.insert(path.to_owned(), code);
                }

                Err(Error::Project(error)) => {
                    unreadable.insert(path.to_owned());
                    self.failures.push(error);
                }

                Err(error) => return Err(error),
            }
        }

        Ok(())
    }
}

fn read(project: &Project, path: &Path, known: &Files) -> Result<Code, Error> {
    let text = project.text(path)?;
    let is_definition = project.is_definition(path)?;

    if let Some(code) = known.get(path)
        && code.text == text
        && code.is_definition == is_definition
    {
        return Ok(code.clone());
    }

    Ok(Code {
        source: native::parse(&text, is_definition)?,
        text,
        is_definition,
    })
}

fn visit(
    project: &Project,
    classes: &dyn Classes,
    module: &Module,
) -> Result<Visit, instar_project::Error> {
    Ok(Visit {
        settings: project.settings(&module.path)?,
        is_roblox: project.is_roblox(&module.path)?,
        imports: project.imports(module, classes)?,
    })
}
