use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use super::{Error, Workspace, data, paths};

impl Workspace {
    /// Prefer overlays to disk and convert data modules to Luau. Cache both hits and misses
    /// (`None`) until invalidation or reload.
    ///
    /// # Errors
    /// Unreadable files, invalid UTF-8 or failed data conversion.
    pub fn source(&self, module: &str) -> Result<Option<Arc<str>>, Error> {
        self.observe(PathBuf::from(module));

        if let Some(source) = self.snapshots.borrow().get(module) {
            return Ok(source.clone());
        }

        self.observations.borrow_mut().take();

        let source = if let Some(source) = self.sources.borrow().get(module) {
            Some(Arc::clone(source))
        } else {
            read(Path::new(module))?
        };

        self.snapshots
            .borrow_mut()
            .insert(module.to_owned(), source.clone());

        Ok(source)
    }

    /// Read uncached files concurrently and return errors for their individual modules.
    #[must_use]
    pub fn prefetch<'module>(
        &self,
        modules: impl Iterator<Item = &'module str>,
    ) -> BTreeMap<&'module str, Error> {
        let mut snapshots = self.snapshots.borrow_mut();
        let overlays = self.sources.borrow();

        let mut pending: Vec<_> = modules
            .filter(|module| !snapshots.contains_key(*module) && !overlays.contains_key(*module))
            .map(|module| (module, Ok(None)))
            .collect();

        let mut errors = BTreeMap::new();

        if pending.len() < 2 {
            return errors;
        }

        self.observations.borrow_mut().take();
        let workers = thread::available_parallelism().map_or(1, usize::from);
        let size = pending.len().div_ceil(workers);

        thread::scope(|scope| {
            for group in pending.chunks_mut(size) {
                scope.spawn(|| {
                    for (module, result) in group {
                        *result = read(Path::new(module));
                    }
                });
            }
        });

        for (module, result) in pending {
            match result {
                Ok(source) => {
                    snapshots.insert(module.to_owned(), source);
                }

                Err(error) => {
                    errors.insert(module, error);
                }
            }
        }

        errors
    }

    /// Get previously read text without disk access.
    #[must_use]
    pub fn snapshot(&self, module: &str) -> Option<Arc<str>> {
        self.snapshots.borrow().get(module).cloned().flatten()
    }

    /// Drop cached text while keeping the overlay.
    pub fn invalidate(&self, module: &str) {
        self.snapshots.borrow_mut().remove(module);
        self.observations.borrow_mut().take();
    }

    /// Reread and report changes to content or availability. Overlays still win.
    ///
    /// # Errors
    /// File read or data conversion failed.
    pub fn refresh(&self, module: &str) -> Result<bool, Error> {
        let previous = self.snapshot(module);
        self.invalidate(module);

        Ok(previous != self.source(module)?)
    }

    /// Overlay text without writing to disk. Returns the module key. Overlays survive reloads.
    ///
    /// # Errors
    /// Requires a UTF-8 `.lua` or `.luau` path with an existing parent. Rejects directories and
    /// other non-file destinations.
    pub fn set_source(&self, path: &Path, source: impl Into<Arc<str>>) -> Result<String, Error> {
        let path = paths::identity(&self.root.join(path))?;

        if !paths::is_source(&path)
            || paths::metadata(&path)?.is_some_and(|metadata| !metadata.is_file())
        {
            return Err(Error::Path {
                path,
                reason: "Expected a `.luau` or `.lua` source file.",
            });
        }

        let module = paths::text(&path)?;
        self.invalidate(&module);

        self.sources
            .borrow_mut()
            .insert(module.clone(), source.into());

        Ok(module)
    }

    /// Replace an existing overlay by its validated module key.
    #[must_use]
    pub fn update_source(&self, module: &str, source: &Arc<str>) -> bool {
        let mut sources = self.sources.borrow_mut();

        let Some(previous) = sources.get_mut(module) else {
            return false;
        };

        previous.clone_from(source);
        self.invalidate(module);

        true
    }

    /// Remove the overlay and cached text. Returns whether an overlay existed.
    pub fn remove_source(&self, module: &str) -> bool {
        self.invalidate(module);

        self.sources.borrow_mut().remove(module).is_some()
    }
}

fn read(path: &Path) -> Result<Option<Arc<str>>, Error> {
    let is_data = data::is_data(path);

    Ok(if paths::is_source(path) || is_data {
        match fs::read_to_string(path) {
            Ok(source) if is_data => Some(Arc::from(data::convert(path, &source).map_err(
                |reason| Error::Module {
                    path: path.to_owned(),
                    reason,
                },
            )?)),

            Ok(source) => Some(Arc::from(source)),

            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
                    || !paths::metadata(path)?.is_some_and(|metadata| metadata.is_file()) =>
            {
                None
            }

            Err(source) => {
                return Err(Error::Filesystem {
                    path: path.to_owned(),
                    source,
                });
            }
        }
    } else {
        None
    })
}
