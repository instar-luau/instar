use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use instar_project::Project;

use notify::{
    Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _,
    event::{AccessKind, AccessMode},
};

/// What happened on the disk.
#[derive(Debug)]
pub enum Change {
    /// Files or folders that may have changed.
    Paths(Vec<PathBuf>),

    /// Some changes went unnoticed, so anything may have changed.
    Lost,
}

/// Failure to watch files.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The operating system refused to start watching.
    #[error("Could not start watching files.")]
    Start(#[source] notify::Error),

    /// A folder cannot be watched.
    #[error("Could not watch `{}`.", path.display())]
    Folder {
        /// Folder with the files.
        path: PathBuf,

        /// What went wrong.
        source: notify::Error,
    },
}

/// Watches the folder of a project, and folders outside it that the project reads.
pub struct Watcher {
    watcher: RecommendedWatcher,
    root: PathBuf,
    mode: RecursiveMode,
    outside: HashSet<PathBuf>,
}

impl Watcher {
    /// Starts reporting changes in a folder, and in the folders inside it unless told otherwise.
    ///
    /// # Errors
    /// The operating system does not allow it.
    pub fn new(
        root: &Path,
        is_recursive: bool,
        report: impl Fn(Change) + Send + 'static,
    ) -> Result<Self, Error> {
        let mut watcher = notify::recommended_watcher(move |event| {
            if let Some(change) = change(event) {
                report(change);
            }
        })
        .map_err(Error::Start)?;

        let mode = if is_recursive {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };

        watch(&mut watcher, root, mode)?;

        Ok(Self {
            watcher,
            root: root.to_owned(),
            mode,
            outside: HashSet::new(),
        })
    }

    /// Also watches what a project reads outside its folder.
    ///
    /// Returns the paths that were not watched before, which may have changed since they were read.
    ///
    /// # Errors
    /// The operating system does not allow it.
    pub fn follow(&mut self, project: &Project) -> Result<HashSet<PathBuf>, Error> {
        self.outside.retain(|directory| directory.is_dir());

        let mut added = HashSet::new();

        for path in project.outside() {
            let mut directories = path.ancestors().filter(|directory| directory.is_dir());

            let Some(directory) = directories.next() else {
                continue;
            };

            for directory in [Some(directory), directory.parent()].into_iter().flatten() {
                let is_inside =
                    self.mode == RecursiveMode::Recursive && directory.starts_with(&self.root);

                if is_inside || self.outside.contains(directory) {
                    continue;
                }

                watch(&mut self.watcher, directory, RecursiveMode::NonRecursive)?;
                self.outside.insert(directory.to_owned());
                added.insert(path.clone());
            }
        }

        Ok(added)
    }
}

fn watch(watcher: &mut RecommendedWatcher, path: &Path, mode: RecursiveMode) -> Result<(), Error> {
    watcher.watch(path, mode).map_err(|source| Error::Folder {
        path: path.to_owned(),
        source,
    })
}

fn change(event: notify::Result<Event>) -> Option<Change> {
    match event {
        Ok(event) if is_harmless(event.kind) => None,

        Ok(event) if !event.need_rescan() && !event.paths.is_empty() => {
            Some(Change::Paths(event.paths))
        }

        Ok(_) => Some(Change::Lost),

        Err(error) => {
            tracing::debug!(%error, "Reading everything again.");

            Some(Change::Lost)
        }
    }
}

fn is_harmless(kind: EventKind) -> bool {
    matches!(kind, EventKind::Access(kind) if kind != AccessKind::Close(AccessMode::Write))
}
