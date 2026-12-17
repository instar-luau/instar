use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use instar_core::workspace::{is_configuration, is_module};

use notify::{
    Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _, event::ModifyKind,
};

#[derive(Default)]
pub(super) struct Watch {
    roots: BTreeMap<PathBuf, Option<RecommendedWatcher>>,
    paths: Arc<Mutex<BTreeSet<PathBuf>>>,
}

impl Watch {
    pub(super) fn start(&mut self, root: &Path) -> bool {
        if let Some(watcher) = self.roots.get(root) {
            return watcher.is_some();
        }

        let watcher = self.subscribe(root).map_err(|error| {
            tracing::warn!(%error, path = %root.display(), "Cannot watch workspace; rescanning on request.");
        }).ok();

        let active = watcher.is_some();
        self.roots.insert(root.to_owned(), watcher);

        active
    }

    fn subscribe(&self, root: &Path) -> notify::Result<RecommendedWatcher> {
        let paths = Arc::clone(&self.paths);
        let directory = root.to_owned();

        let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
            let mut paths = paths
                .lock()
                .expect("Internal error: file event mutex is poisoned.");

            match result {
                Ok(event) if !event.need_rescan() && !event.paths.is_empty() => {
                    match event.kind {
                        EventKind::Access(_) => {}

                        EventKind::Modify(ModifyKind::Name(_)) | EventKind::Remove(_) => {
                            paths.extend(event.paths);
                        }

                        _ => paths.extend(event.paths.into_iter().filter(|path| {
                            is_module(path) || is_configuration(path) || path.is_dir()
                        })),
                    }
                }

                Ok(_) => {
                    paths.insert(directory.clone());
                }

                Err(error) => {
                    tracing::warn!(%error, "Lost file events; rescanning workspace.");
                    paths.insert(directory.clone());
                }
            }
        })?;

        watcher.watch(root, RecursiveMode::Recursive)?;

        Ok(watcher)
    }

    pub(super) fn take(&self) -> Vec<PathBuf> {
        let mut paths = self
            .paths
            .lock()
            .expect("Internal error: file event mutex is poisoned.");

        mem::take(&mut *paths).into_iter().collect()
    }

    pub(super) fn retain(&mut self, roots: &BTreeSet<PathBuf>) {
        self.roots.retain(|root, _| roots.contains(root));
    }
}
