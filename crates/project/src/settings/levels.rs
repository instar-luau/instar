use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use super::{
    Evaluate, Settings,
    files::{LUAU, MAIN},
    layer::Layer,
    luau::Luau,
    selections::{Selections, Status},
};

use crate::{
    Error, Origin, Problem,
    disk::Disk,
    ignores::Ignores,
    memo::{Memo, Shared},
    paths::join,
    verdict::Verdict,
};

/// Where settings come from besides the files that a project contains.
#[derive(Clone, Debug)]
pub struct Launch {
    /// Files that replace every discovered `instar.toml`.
    pub files: Vec<PathBuf>,

    /// `FIELD=JSON` assignments that come last.
    pub overrides: Vec<String>,

    /// Runs `.config.luau` files.
    pub evaluate: Evaluate,

    /// Whether only the files directly inside the folder matter, so that no projects are looked for
    /// in the folders below it.
    pub is_shallow: bool,
}

#[derive(Clone)]
enum Contents {
    Luau(Arc<Luau>),
    Layer(Arc<Layer>),
}

#[derive(Clone)]
struct Parsed {
    contents: Option<Contents>,
    problem: Option<Problem>,
}

type Anchored<Item> = Vec<(Arc<Path>, Arc<Item>)>;

#[derive(Default)]
struct Stack {
    layers: Anchored<Layer>,
    selections: Arc<Selections>,
}

struct Level {
    luau: Anchored<Luau>,
    stack: Arc<Stack>,
    settings: Arc<Settings>,
}

pub(crate) struct Levels {
    launch: Arc<Launch>,
    base: Arc<Stack>,
    overrides: Arc<Anchored<Layer>>,
    problems: Arc<Vec<Problem>>,
    stacks: Memo<PathBuf, Arc<Stack>>,
    levels: Memo<PathBuf, Arc<Level>>,
    statuses: Memo<PathBuf, Status>,
    ignores: Ignores,
    parsed: Shared<PathBuf, Parsed>,

    previous: HashMap<PathBuf, Contents>,
}

impl Levels {
    pub(crate) fn new(launch: Launch, disk: &Disk) -> Result<Self, Error> {
        let mut problems = Vec::new();
        let mut overrides = Vec::new();

        for assignment in &launch.overrides {
            match Layer::assign(assignment) {
                Ok(layer) => overrides.push((Arc::from(disk.root()), Arc::new(layer))),
                Err(problem) => problems.push(problem),
            }
        }

        Self::open(
            disk,
            Arc::new(launch),
            Arc::new(overrides),
            Arc::new(problems),
            HashMap::new(),
        )
    }

    pub(crate) fn reload(&self, disk: &Disk) -> Result<Self, Error> {
        let mut previous = self.previous.clone();

        previous.extend(
            self.parsed
                .entries()
                .filter_map(|(path, parsed)| Some((path, parsed.contents?))),
        );

        Self::open(
            disk,
            Arc::clone(&self.launch),
            Arc::clone(&self.overrides),
            Arc::clone(&self.problems),
            previous,
        )
    }

    fn open(
        disk: &Disk,
        launch: Arc<Launch>,
        overrides: Arc<Anchored<Layer>>,
        problems: Arc<Vec<Problem>>,
        previous: HashMap<PathBuf, Contents>,
    ) -> Result<Self, Error> {
        let mut levels = Self {
            launch,
            base: Arc::default(),
            overrides,
            problems,
            stacks: Memo::default(),
            levels: Memo::default(),
            statuses: Memo::default(),
            ignores: Ignores::default(),
            parsed: Shared::default(),
            previous,
        };

        let mut layers = Vec::new();

        for file in &levels.launch.files {
            let path = join(disk.root(), file);

            let Some(path) = disk.find_file(&path)? else {
                return Err(Error::Path {
                    path,
                    reason: "This settings file does not exist.",
                });
            };

            if let Some(Contents::Layer(layer)) = levels.read(disk, &path)? {
                layers.push((anchor(&path), layer));
            }
        }

        levels.base = Arc::new(Stack::new(layers, &levels.overrides));

        Ok(levels)
    }

    pub(crate) fn overrides(&self) -> &[String] {
        &self.launch.overrides
    }

    pub(crate) fn luau_files(
        &self,
        disk: &Disk,
        directory: &Path,
    ) -> Result<Vec<(PathBuf, Arc<Luau>)>, Error> {
        let mut files = Vec::new();

        for (directory, luau) in &self.level(disk, directory)?.luau {
            for name in LUAU {
                if let Some(path) = disk.find_file(&directory.join(name))? {
                    files.push((path, Arc::clone(luau)));
                }
            }
        }

        Ok(files)
    }

    pub(crate) fn main_files(&self, disk: &Disk, directory: &Path) -> Result<Vec<PathBuf>, Error> {
        let stack = self.stack(disk, directory)?;

        Ok(stack
            .layers
            .iter()
            .filter_map(|(_, layer)| layer.file.clone())
            .collect())
    }

    pub(crate) fn is_shallow(&self) -> bool {
        self.launch.is_shallow
    }

    pub(crate) fn status(
        &self,
        disk: &Disk,
        path: &Path,
        is_directory: bool,
    ) -> Result<Status, Error> {
        self.decide(
            disk,
            path,
            is_directory,
            |directory| self.folder(disk, directory),
            |_| (),
        )
    }

    pub(crate) fn explained<Reason>(
        &self,
        disk: &Disk,
        path: &Path,
        is_directory: bool,
        reason: fn(Verdict<'_>) -> Reason,
    ) -> Result<Status<Reason>, Error> {
        self.decide(
            disk,
            path,
            is_directory,
            |directory| self.explained(disk, directory, true, reason),
            reason,
        )
    }

    fn decide<Reason>(
        &self,
        disk: &Disk,
        path: &Path,
        is_directory: bool,
        outer: impl FnOnce(&Path) -> Result<Status<Reason>, Error>,
        reason: impl Fn(Verdict<'_>) -> Reason,
    ) -> Result<Status<Reason>, Error> {
        if path == disk.root() {
            return Ok(Status::default());
        }

        let directory = path.parent().unwrap_or(path);
        let selections = self.selections(disk, directory)?;

        if !path.starts_with(disk.root()) {
            return Ok(selections.status(Status::default(), path, is_directory, || None, reason));
        }

        let outer = outer(directory)?;
        let folder = self.ignores.folder(disk, directory)?;

        let ignored = || {
            self.ignores
                .decide(disk, folder.as_deref(), path, is_directory)
        };

        Ok(selections.status(outer, path, is_directory, ignored, reason))
    }

    pub(crate) fn folder(&self, disk: &Disk, directory: &Path) -> Result<Status, Error> {
        self.statuses
            .try_get_or_insert(directory, || self.status(disk, directory, true))
    }

    pub(crate) fn has_exceptions(&self, disk: &Disk, directory: &Path) -> Result<bool, Error> {
        self.selections(disk, directory)
            .map(|selections| selections.has_exceptions())
    }

    pub(crate) fn settings(&self, disk: &Disk, directory: &Path) -> Result<Arc<Settings>, Error> {
        self.level(disk, directory)
            .map(|level| Arc::clone(&level.settings))
    }

    fn selections(&self, disk: &Disk, directory: &Path) -> Result<Arc<Selections>, Error> {
        self.stack(disk, directory)
            .map(|stack| Arc::clone(&stack.selections))
    }

    fn stack(&self, disk: &Disk, directory: &Path) -> Result<Arc<Stack>, Error> {
        if !self.launch.files.is_empty() {
            return Ok(Arc::clone(&self.base));
        }

        self.stacks.try_get_or_insert(directory, || {
            let inherited = match directory.parent() {
                Some(parent) => self.stack(disk, parent)?,
                None => Arc::clone(&self.base),
            };

            let Some(path) = disk.find_file(&directory.join(MAIN))? else {
                return Ok(inherited);
            };

            let Some(Contents::Layer(layer)) = self.read(disk, &path)? else {
                return Ok(inherited);
            };

            let mut layers = inherited.layers.clone();
            layers.push((Arc::from(directory), layer));

            Ok(Arc::new(Stack::new(layers, &self.overrides)))
        })
    }

    fn level(&self, disk: &Disk, directory: &Path) -> Result<Arc<Level>, Error> {
        self.levels.try_get_or_insert(directory, || {
            let stack = self.stack(disk, directory)?;

            let inherited = match directory.parent() {
                Some(parent) => Some(self.level(disk, parent)?),
                None => None,
            };

            let own = self.luau(disk, directory)?;

            if let Some(inherited) = &inherited
                && own.is_none()
                && Arc::ptr_eq(&inherited.stack, &stack)
            {
                return Ok(Arc::clone(inherited));
            }

            let mut luau = inherited.map_or_else(Vec::new, |inherited| inherited.luau.clone());
            luau.extend(own.map(|own| (Arc::from(directory), own)));

            let settings = Settings::new(
                luau.iter().map(|(base, luau)| (&**base, &**luau)),
                paired(&stack.layers).chain(paired(&self.overrides)),
            );

            Ok(Arc::new(Level {
                luau,
                stack,
                settings: Arc::new(settings),
            }))
        })
    }

    fn luau(&self, disk: &Disk, directory: &Path) -> Result<Option<Arc<Luau>>, Error> {
        let mut found = Vec::new();

        for name in LUAU {
            found.extend(disk.find_file(&directory.join(name))?);
        }

        match found.as_slice() {
            [] => Ok(None),
            [path] => self.aliases(disk, path),

            [path, ..] => {
                let problem = Problem {
                    origin: Origin::Luau,
                    path: Some(path.clone()),
                    range: 0..0,
                    message: "Use either `.luaurc` or `.config.luau` in a folder.".to_owned(),
                };

                self.parsed.insert(
                    path.clone(),
                    Parsed {
                        contents: None,
                        problem: Some(problem),
                    },
                );

                Ok(None)
            }
        }
    }

    fn read(&self, disk: &Disk, path: &Path) -> Result<Option<Contents>, Error> {
        let text = disk.text(path)?;

        let parsed = self.parsed.get_or_insert(path, || {
            let contents = match path.extension().and_then(|extension| extension.to_str()) {
                Some("toml") => Layer::parse(path, &text).map(Arc::new).map(Contents::Layer),

                Some("luau") => Luau::evaluate(path, &text, self.launch.evaluate)
                    .map(Arc::new)
                    .map(Contents::Luau),

                _ => Luau::parse(path, &text).map(Arc::new).map(Contents::Luau),
            };

            match contents {
                Ok(contents) => Parsed {
                    contents: Some(contents),
                    problem: None,
                },

                Err(problem) => Parsed {
                    contents: self.previous.get(path).cloned(),
                    problem: Some(problem),
                },
            }
        });

        Ok(parsed.contents)
    }

    pub(crate) fn aliases(&self, disk: &Disk, path: &Path) -> Result<Option<Arc<Luau>>, Error> {
        Ok(match self.read(disk, path)? {
            Some(Contents::Luau(luau)) => Some(luau),
            _ => None,
        })
    }

    pub(crate) fn has_read(&self, path: &Path) -> bool {
        self.parsed.contains(path)
    }

    pub(crate) fn problems(&self) -> Vec<Problem> {
        self.problems
            .iter()
            .cloned()
            .chain(
                self.parsed
                    .entries()
                    .filter_map(|(_, parsed)| parsed.problem),
            )
            .collect()
    }
}

fn anchor(path: &Path) -> Arc<Path> {
    path.parent().unwrap_or(path).into()
}

fn paired(layers: &Anchored<Layer>) -> impl Iterator<Item = (&Path, &Layer)> {
    layers.iter().map(|(base, layer)| (&**base, &**layer))
}

impl Stack {
    fn new(layers: Anchored<Layer>, overrides: &Anchored<Layer>) -> Self {
        let selections = Selections::new(paired(&layers).chain(paired(overrides)));

        Self {
            layers,
            selections: Arc::new(selections),
        }
    }
}
