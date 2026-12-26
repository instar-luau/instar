use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use instar_syntax::{Exports, File, exports};
use rayon::iter::{IntoParallelIterator as _, ParallelIterator as _};

use super::{
    Error, Problem,
    boundary::{boundary, dependency},
    data::{convert, is_data},
    disk::Disk,
    explanation::{Explanation, explain},
    instances::{Location, Trees},
    memo::Memo,
    modules::{
        Classes, Import, Module, Navigator, Reference, Relocation, Relocator, Routes, Step, Usage,
        references, usages,
    },
    paths::{canonical, is_definition},
    selection::{is_selected, select},
    settings::{Launch, Levels, Purpose, Settings, is_configuration, is_ignore_file},
    style::{Inferred, Style, Tally},
};

/// Files, settings, and instances as of one moment.
///
/// Clones share everything that was read or computed so far. A change makes a new project that
/// shares whatever the change does not affect.
#[derive(Clone)]
pub struct Project {
    disk: Disk,
    levels: Arc<Levels>,
    trees: Arc<Trees>,
    references: Arc<Memo<PathBuf, Arc<[Reference]>>>,
    expressions: Arc<Memo<PathBuf, Arc<[Vec<Step>]>>>,
    exports: Arc<Memo<PathBuf, Arc<Exports>>>,
    importable: Arc<OnceLock<Arc<[Importable]>>>,
    tally: Arc<OnceLock<Tally>>,
}

/// Module that imports can be suggested of.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Importable {
    /// File with the code.
    pub path: PathBuf,

    /// Folder that code must be in to import it, if a dependency keeps it private.
    ///
    /// Folders whose names start with `.` or `_` are private, and a folder with an `init` file only
    /// shares that file.
    pub boundary: Option<PathBuf>,

    /// Whether it belongs to an ignored folder.
    pub is_dependency: bool,
}

impl Project {
    /// Opens the project in a folder. Nothing but settings given at launch is read yet.
    ///
    /// # Errors
    /// The folder or a settings file does not exist.
    pub fn open(root: &Path, launch: Launch) -> Result<Self, Error> {
        let root = canonical(root)?
            .filter(|root| root.is_dir())
            .ok_or_else(|| Error::Path {
                path: root.to_owned(),
                reason: "Expected a folder.",
            })?;

        let disk = Disk::new(&root);

        Ok(Self {
            levels: Arc::new(Levels::new(launch, &disk)?),
            disk,
            trees: Arc::default(),
            references: Arc::default(),
            expressions: Arc::default(),
            exports: Arc::default(),
            importable: Arc::default(),
            tally: Arc::default(),
        })
    }

    /// Returns the folder of the project, with links followed.
    #[must_use]
    pub fn root(&self) -> &Path {
        self.disk.root()
    }

    /// Returns the path that identifies a file, whether or not it exists.
    ///
    /// # Errors
    /// A folder is inaccessible.
    pub fn identify(&self, path: &Path) -> Result<PathBuf, Error> {
        self.disk.identify(path)
    }

    /// Returns files that an editor has open.
    pub fn open_files(&self) -> impl ExactSizeIterator<Item = (&Path, &File)> {
        self.disk
            .open_files()
            .iter()
            .map(|(path, file)| (path.as_path(), file))
    }

    /// Returns a file, parsed. Data files become the modules that Rojo makes of them.
    ///
    /// # Errors
    /// The file is inaccessible or malformed data.
    pub fn file(&self, path: &Path) -> Result<File, Error> {
        if let Some(file) = self.disk.open_files().get(path) {
            return Ok(file.clone());
        }

        self.text(path).map(File::new)
    }

    /// Returns the text that [`Self::file`] parses.
    ///
    /// # Errors
    /// The file is inaccessible or malformed data.
    pub fn text(&self, path: &Path) -> Result<Arc<str>, Error> {
        let text = self.contents(path)?;

        if !is_data(path) || self.disk.open_files().contains_key(path) {
            return Ok(text);
        }

        convert(path, &text)
            .map(Arc::from)
            .map_err(|reason| Error::Data {
                path: path.to_owned(),
                reason,
            })
    }

    /// Returns a file as it is, or as an editor shows it.
    ///
    /// # Errors
    /// The file is inaccessible.
    pub fn contents(&self, path: &Path) -> Result<Arc<str>, Error> {
        self.disk.text(path)
    }

    /// Returns the settings for a file.
    ///
    /// # Errors
    /// A settings file is inaccessible.
    pub fn settings(&self, path: &Path) -> Result<Arc<Settings>, Error> {
        self.levels
            .settings(&self.disk, path.parent().unwrap_or(path))
    }

    /// Returns where the settings for a file or folder come from, and why it is left out.
    ///
    /// # Errors
    /// A settings or project file is inaccessible.
    pub fn explain(&self, path: &Path) -> Result<Explanation, Error> {
        explain(self, path)
    }

    /// Returns how a file imports modules, or how the project does if the file imports nothing.
    ///
    /// # Errors
    /// A file, folder, or settings file is inaccessible.
    pub fn style(&self, path: &Path) -> Result<Style, Error> {
        let settings = self.settings(path)?;

        if let (Some(binding), Some(require)) = (settings.binding, settings.require) {
            return Ok(Style { binding, require });
        }

        let mut inferred = self.inferred(path)?;
        inferred.binding = settings.binding.or(inferred.binding);
        inferred.require = settings.require.or(inferred.require);

        Ok(inferred.style())
    }

    pub(crate) fn inferred(&self, path: &Path) -> Result<Inferred, Error> {
        let own = self.tally(path)?.inferred();

        if own.binding.is_some() && own.require.is_some() {
            return Ok(own);
        }

        let whole = self.whole()?.inferred();

        Ok(Inferred {
            binding: own.binding.or(whole.binding),
            require: own.require.or(whole.require),
        })
    }

    fn tally(&self, path: &Path) -> Result<Tally, Error> {
        self.file(path).map(|file| Tally::new(&file))
    }

    pub(crate) fn whole(&self) -> Result<Tally, Error> {
        if let Some(tally) = self.tally.get() {
            return Ok(*tally);
        }

        let tally = self
            .select(&[], Purpose::Own)?
            .into_par_iter()
            .filter_map(|path| self.tally(&path).ok())
            .reduce(Tally::default, Tally::add);

        Ok(*self.tally.get_or_init(|| tally))
    }

    /// Finds the source files that inputs stand for. No inputs stand for the whole project.
    ///
    /// Files given by name to a command are never left out.
    ///
    /// # Errors
    /// An input does not exist, is inaccessible, or is not a source file.
    pub fn select(&self, inputs: &[PathBuf], purpose: Purpose) -> Result<Vec<PathBuf>, Error> {
        select(&self.disk, &self.levels, inputs, purpose)
    }

    /// Returns whether settings select a file.
    ///
    /// # Errors
    /// A settings file is inaccessible.
    pub fn is_selected(&self, path: &Path, purpose: Purpose) -> Result<bool, Error> {
        is_selected(&self.disk, &self.levels, path, purpose)
    }

    /// Returns every module that imports can be suggested of.
    ///
    /// # Errors
    /// A folder or settings file is inaccessible.
    pub fn importable(&self) -> Result<Arc<[Importable]>, Error> {
        if let Some(found) = self.importable.get() {
            return Ok(Arc::clone(found));
        }

        let found: Vec<_> = self
            .select(&[], Purpose::Import)?
            .into_par_iter()
            .map(|path| {
                let dependency = dependency(&self.disk, &self.levels, &path)?;

                Ok(Importable {
                    boundary: match &dependency {
                        Some(dependency) => boundary(&self.disk, dependency, &path)?,
                        None => None,
                    },
                    is_dependency: dependency.is_some(),
                    path,
                })
            })
            .collect::<Result<_, Error>>()?;

        Ok(Arc::clone(self.importable.get_or_init(|| found.into())))
    }

    /// Returns what other modules can use of a file, as far as that shows without types.
    ///
    /// # Errors
    /// The file is inaccessible or malformed data.
    pub fn exports(&self, path: &Path) -> Result<Arc<Exports>, Error> {
        self.exports
            .try_get_or_insert(path, || Ok(Arc::new(exports(&self.file(path)?))))
    }

    fn locations(&self, path: &Path) -> Result<Vec<Location>, Error> {
        let settings = self.settings(path)?;

        self.trees
            .locations(&self.disk, &self.levels, &settings, path)
    }

    pub(crate) fn levels(&self) -> &Levels {
        &self.levels
    }

    pub(crate) fn disk(&self) -> &Disk {
        &self.disk
    }

    pub(crate) fn covering(&self, path: &Path) -> Result<Option<PathBuf>, Error> {
        let settings = self.settings(path)?;

        self.trees
            .covering(&self.disk, &self.levels, &settings, path)
    }

    /// Returns whether a file uses Roblox, which it does if a project turns it into an instance or
    /// is next to it or above it.
    ///
    /// # Errors
    /// A settings or project file is inaccessible.
    pub fn is_roblox(&self, path: &Path) -> Result<bool, Error> {
        match self.settings(path)?.environment.roblox {
            Some(is_roblox) => Ok(is_roblox),
            None => Ok(self.covering(path)?.is_some()),
        }
    }

    /// Returns whether a file declares types for other files, which allows `declare` in it.
    ///
    /// # Errors
    /// A settings file is inaccessible.
    pub fn is_definition(&self, path: &Path) -> Result<bool, Error> {
        Ok(is_definition(path)
            || self
                .settings(path)?
                .environment
                .definitions
                .iter()
                .any(|definition| definition == path))
    }

    /// Returns every script that a file provides the code of, or the file itself.
    ///
    /// # Errors
    /// A settings or project file is inaccessible.
    pub fn modules(&self, path: &Path) -> Result<Vec<Module>, Error> {
        let mut modules: Vec<_> = self
            .locations(path)?
            .into_iter()
            .map(|location| Module {
                path: path.to_owned(),
                location: Some(location),
            })
            .collect();

        if modules.is_empty() {
            modules.push(Module {
                path: path.to_owned(),
                location: None,
            });
        }

        Ok(modules)
    }

    /// Returns the `require` calls of a module that Luau follows, in order.
    ///
    /// # Errors
    /// A file or folder is inaccessible.
    pub fn imports(&self, module: &Module, classes: &dyn Classes) -> Result<Vec<Import>, Error> {
        self.references(&module.path)?
            .iter()
            .map(|reference| self.navigator().import(module, reference, classes))
            .collect()
    }

    pub(crate) fn references(&self, path: &Path) -> Result<Arc<[Reference]>, Error> {
        self.references
            .try_get_or_insert(path, || Ok(references(&self.file(path)?).into()))
    }

    /// Returns the instances that decide what the code of a module sees.
    ///
    /// Scripts that share a file, see alike instances, and import alike modules are alike themselves.
    ///
    /// # Errors
    /// The file is inaccessible.
    pub fn usages(&self, module: &Module, classes: &dyn Classes) -> Result<Vec<Usage>, Error> {
        let Some(script) = &module.location else {
            return Ok(Vec::new());
        };

        let expressions = self
            .expressions
            .try_get_or_insert(module.path.as_path(), || {
                Ok::<_, Error>(usages(&self.file(&module.path)?).into())
            })?;

        Ok(Navigator::usages(script, &expressions, classes))
    }

    /// Returns what follows the paths of `require` calls.
    #[must_use]
    pub fn navigator(&self) -> Navigator<'_> {
        Navigator::new(&self.disk, &self.levels)
    }

    /// Returns ways to refer to other modules from a file.
    ///
    /// # Errors
    /// A file or folder is inaccessible.
    pub fn routes(&self, path: &Path) -> Result<Routes<'_>, Error> {
        Routes::new(self.navigator(), self.modules(path)?)
    }

    /// Returns mistakes in the settings, projects, and sourcemaps read so far.
    #[must_use]
    pub fn problems(&self) -> Vec<Problem> {
        let mut problems = self.levels.problems();
        problems.extend(self.trees.problems());

        problems.sort_by(|left, right| {
            (&left.path, left.range.start).cmp(&(&right.path, right.range.start))
        });

        problems
    }

    /// Returns the files and folders outside the root that were read so far.
    #[must_use]
    pub fn outside(&self) -> Vec<PathBuf> {
        self.disk.outside()
    }

    /// Opens, replaces, or closes a file in the editor. Its text hides the one on the disk.
    ///
    /// # Errors
    /// A folder is inaccessible.
    pub fn edit(&self, path: &Path, file: Option<File>) -> Result<Self, Error> {
        self.with(self.disk.edit(path, file)?, &[path.to_owned()])
    }

    /// Reads files and folders again that changed on the disk.
    ///
    /// # Errors
    /// A folder is inaccessible.
    pub fn change(&self, paths: &[PathBuf]) -> Result<Self, Error> {
        let disk = self.disk.change(paths)?;

        let is_unnoticed = |path: &PathBuf| self.trees.is_affected(path) || is_ignore_file(path);

        if disk.is_same(&self.disk) && !paths.iter().any(is_unnoticed) {
            return Ok(self.clone());
        }

        self.with(disk, paths)
    }

    /// Finds the changes that keep imports working when files and folders move.
    ///
    /// Each move has an old and a new path.
    ///
    /// # Errors
    /// A file or folder is inaccessible.
    pub fn relocate(
        &self,
        moves: &[(PathBuf, PathBuf)],
        classes: &(dyn Classes + Sync),
    ) -> Result<Relocation, Error> {
        let disk = self.disk.moved(moves);
        let is_kept = |path: &PathBuf| *disk.place(path) == **path;

        let after = Self {
            levels: Arc::new(self.levels.reload(&disk)?),
            trees: Arc::new(self.trees.reload()),
            references: self.references.retained(|path, _| is_kept(path)),
            expressions: Arc::default(),
            exports: Arc::default(),
            importable: Arc::default(),
            tally: Arc::default(),
            disk: disk.clone(),
        };

        let relocator = Relocator {
            before: self,
            after: &after,
            classes,
        };

        let mut paths = self.select(&[], Purpose::Index)?;

        paths.extend(self.disk.open_files().keys().cloned());
        paths.sort_unstable();
        paths.dedup();

        let found: Vec<_> = paths
            .into_par_iter()
            .map(|path| Ok((relocator.file(&path)?, path)))
            .collect::<Result<_, Error>>()?;

        let mut relocation = Relocation::default();

        for ((edits, is_incomplete), path) in found {
            if is_incomplete {
                relocation.failures.insert(path.clone());
            }

            if !edits.is_empty() {
                relocation.edits.insert(path, edits);
            }
        }

        Ok(relocation)
    }

    pub(crate) fn place<'path>(&self, path: &'path Path) -> Cow<'path, Path> {
        self.disk.place(path)
    }

    /// Returns whether nothing that this read differs in another project.
    #[must_use]
    pub fn is_same(&self, other: &Self) -> bool {
        self.disk.is_same(&other.disk)
            && Arc::ptr_eq(&self.levels, &other.levels)
            && Arc::ptr_eq(&self.trees, &other.trees)
    }

    fn with(&self, disk: Disk, paths: &[PathBuf]) -> Result<Self, Error> {
        let has_same_settings = disk.has_same_names(&self.disk)
            && !paths
                .iter()
                .any(|path| is_configuration(path) || self.levels.has_read(path));

        let levels = if has_same_settings {
            Arc::clone(&self.levels)
        } else {
            Arc::new(self.levels.reload(&disk)?)
        };

        let has_same_trees =
            has_same_settings && !paths.iter().any(|path| self.trees.is_affected(path));

        let trees = if has_same_trees {
            Arc::clone(&self.trees)
        } else {
            Arc::new(self.trees.reload())
        };

        let is_kept = |path: &PathBuf| !paths.iter().any(|changed| path.starts_with(changed));

        Ok(Self {
            disk,
            levels,
            trees,
            references: self.references.retained(|path, _| is_kept(path)),
            expressions: self.expressions.retained(|path, _| is_kept(path)),
            exports: self.exports.retained(|path, _| is_kept(path)),
            importable: if has_same_settings {
                Arc::clone(&self.importable)
            } else {
                Arc::default()
            },
            tally: if has_same_settings {
                Arc::clone(&self.tally)
            } else {
                Arc::default()
            },
        })
    }
}
