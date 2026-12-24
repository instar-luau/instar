use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use eyre::{Result, WrapErr as _};
use instar_project::Project;
use instar_watcher::Change;

const COLLECTION_LIMIT: Duration = Duration::from_secs(1);

pub(crate) struct Watcher {
    watcher: instar_watcher::Watcher,
    changes: Receiver<Change>,
    root: PathBuf,
    delay: Duration,
}

impl Watcher {
    pub(crate) fn new(root: &Path, delay: Duration) -> Result<Self> {
        let (sender, changes) = mpsc::channel();

        let watcher = instar_watcher::Watcher::new(root, true, move |change| {
            drop(sender.send(change));
        })?;

        Ok(Self {
            watcher,
            changes,
            root: root.to_owned(),
            delay,
        })
    }

    pub(crate) fn wait(&mut self, project: &Project) -> Result<HashSet<PathBuf>> {
        let mut paths = self.watcher.follow(project)?;

        if !paths.is_empty() {
            return Ok(paths);
        }

        let change = self
            .changes
            .recv()
            .wrap_err("Could not keep watching files.")?;

        self.collect(change, project, &mut paths);

        let limit = Instant::now() + COLLECTION_LIMIT;

        while Instant::now() < limit
            && let Ok(change) = self.changes.recv_timeout(self.delay)
        {
            self.collect(change, project, &mut paths);
        }

        Ok(paths)
    }

    fn collect(&self, change: Change, project: &Project, paths: &mut HashSet<PathBuf>) {
        match change {
            Change::Paths(changed) => paths.extend(changed),

            Change::Lost => {
                paths.insert(self.root.clone());
                paths.extend(project.outside());
            }
        }
    }
}
