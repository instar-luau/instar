use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
};

use foldhash::fast::RandomState;

use super::{
    map,
    rojo::{PROJECTS, Rojo},
    rules::is_input,
    search::search,
    tree::{Location, Tree},
};

use crate::{
    Error, Problem, background,
    disk::Disk,
    memo::Memo,
    settings::{Levels, Settings},
};

type Read = (Option<Arc<Tree>>, Option<Problem>);

const MAP: &str = "sourcemap.json";

struct Projects {
    paths: Vec<PathBuf>,
    folders: HashMap<PathBuf, PathBuf, RandomState>,
}

impl Projects {
    fn new(paths: Vec<PathBuf>) -> Self {
        let mut folders = HashMap::default();
        let is_default = |path: &&PathBuf| PROJECTS.iter().any(|name| path.ends_with(name));

        for path in paths.iter().filter(is_default).chain(&paths) {
            if let Some(directory) = path.parent() {
                folders
                    .entry(directory.to_owned())
                    .or_insert_with(|| path.clone());
            }
        }

        Self { paths, folders }
    }
}

#[derive(Default)]
pub(crate) struct Trees {
    projects: OnceLock<Projects>,

    rojo: OnceLock<Rojo>,

    reading: Mutex<()>,

    maps: Memo<(PathBuf, PathBuf), Read>,

    previous: Vec<Arc<Tree>>,
}

impl Trees {
    pub(crate) fn reload(&self) -> Self {
        let mut previous = self.known();

        for tree in &self.previous {
            if !previous.iter().any(|known| known.path() == tree.path()) {
                previous.push(Arc::clone(tree));
            }
        }

        Self {
            previous,
            ..Self::default()
        }
    }

    fn known(&self) -> Vec<Arc<Tree>> {
        self.rojo
            .get()
            .into_iter()
            .flat_map(|rojo| rojo.trees.iter().cloned())
            .chain(self.maps.values().filter_map(|(tree, _)| tree))
            .collect()
    }

    pub(crate) fn is_affected(&self, path: &Path) -> bool {
        is_input(path) || self.maps.keys().any(|(map, _)| map == *path)
    }

    pub(crate) fn active(
        &self,
        disk: &Disk,
        levels: &Levels,
        settings: &Settings,
        path: &Path,
    ) -> Result<Vec<Arc<Tree>>, Error> {
        if settings.environment.roblox == Some(false) {
            return Ok(Vec::new());
        }

        if let Some(maps) = &settings.sourcemaps {
            let mut trees = Vec::new();

            for path in maps {
                trees.extend(self.map(disk, path, disk.root())?);
            }

            return Ok(trees);
        }

        let rojo = self.rojo(disk, levels)?;

        if !rojo.trees.is_empty() || !rojo.problems.is_empty() {
            return Ok(rojo.trees.clone());
        }

        for directory in path.ancestors().skip(1) {
            if let Some(map) = disk.find_file(&directory.join(MAP))? {
                return Ok(self.map(disk, &map, directory)?.into_iter().collect());
            }
        }

        Ok(Vec::new())
    }

    pub(crate) fn locations(
        &self,
        disk: &Disk,
        levels: &Levels,
        settings: &Settings,
        path: &Path,
    ) -> Result<Vec<Location>, Error> {
        let trees = self.active(disk, levels, settings, path)?;

        Ok(trees
            .iter()
            .flat_map(|tree| {
                tree.scripts(path).iter().map(|instance| Location {
                    tree: Arc::clone(tree),
                    instance: *instance,
                })
            })
            .collect())
    }

    pub(crate) fn covering(
        &self,
        disk: &Disk,
        levels: &Levels,
        settings: &Settings,
        path: &Path,
    ) -> Result<Option<PathBuf>, Error> {
        if settings.environment.roblox == Some(false) {
            return Ok(None);
        }

        if settings.sourcemaps.is_none() {
            let projects = self.projects(disk, levels)?;

            for directory in path.ancestors() {
                if let Some(project) = projects.folders.get(directory) {
                    return Ok(Some(project.clone()));
                }

                if projects.paths.is_empty()
                    && let Some(map) = disk.find_file(&directory.join(MAP))?
                {
                    return Ok(Some(map));
                }
            }

            if projects.paths.is_empty() {
                return Ok(None);
            }
        }

        let trees = self.active(disk, levels, settings, path)?;

        let is_inside = |tree: &Tree| {
            tree.path()
                .parent()
                .is_some_and(|directory| path.starts_with(directory))
        };

        Ok(trees
            .iter()
            .find(|tree| !tree.scripts(path).is_empty() || is_inside(tree))
            .map(|tree| tree.path().to_owned()))
    }

    fn map(&self, disk: &Disk, path: &Path, base: &Path) -> Result<Option<Arc<Tree>>, Error> {
        let key = (path.to_owned(), base.to_owned());

        self.maps
            .try_get_or_insert(&key, || {
                let previous = self.previous.iter().find(|tree| tree.path() == path);

                Ok(match map::read(disk, path, base) {
                    Ok(tree) => match previous {
                        Some(previous) if **previous == tree => (Some(Arc::clone(previous)), None),
                        _ => (Some(Arc::new(tree)), None),
                    },

                    Err(problem) => (previous.cloned(), Some(problem)),
                })
            })
            .map(|(tree, _)| tree)
    }

    fn projects(&self, disk: &Disk, levels: &Levels) -> Result<&Projects, Error> {
        self.once(&self.projects, || Ok(Projects::new(search(disk, levels)?)))
    }

    fn rojo(&self, disk: &Disk, levels: &Levels) -> Result<&Rojo, Error> {
        let projects = self.projects(disk, levels)?;

        self.once(&self.rojo, || {
            Rojo::build(disk, &projects.paths, &self.previous)
        })
    }

    fn once<'trees, Value: Send>(
        &self,
        slot: &'trees OnceLock<Value>,
        read: impl FnOnce() -> Result<Value, Error> + Send,
    ) -> Result<&'trees Value, Error> {
        if let Some(value) = slot.get() {
            return Ok(value);
        }

        let _reading = self.reading.lock().unwrap_or_else(PoisonError::into_inner);

        if let Some(value) = slot.get() {
            return Ok(value);
        }

        let value = background::run(read)?;

        Ok(slot.get_or_init(|| value))
    }

    pub(crate) fn problems(&self) -> Vec<Problem> {
        self.rojo
            .get()
            .into_iter()
            .flat_map(|rojo| rojo.problems.iter().cloned())
            .chain(self.maps.values().filter_map(|(_, problem)| problem))
            .collect()
    }
}
