use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Arc,
};

use super::Workspace;

/// Immutable dependencies and source snapshots observed by a workspace.
pub struct Observations {
    /// Observed paths whose changes can affect the analysis, excluding reload dependencies.
    pub dependencies: BTreeSet<PathBuf>,

    /// Inputs whose changes require rebuilding native state, shared until configuration changes.
    pub reload_dependencies: Arc<BTreeSet<PathBuf>>,

    /// Source contents associated with observed dependencies.
    pub sources: BTreeMap<String, Arc<str>>,
}

impl Workspace {
    /// Share observations until their dependencies or source snapshots change.
    #[must_use]
    pub fn observations(&self) -> Arc<Observations> {
        let mut cached = self.observations.borrow_mut();

        Arc::clone(cached.get_or_insert_with(|| {
            let reload_dependencies = Arc::clone(
                self.reload_inputs
                    .borrow_mut()
                    .get_or_insert_with(|| Arc::new(self.reload_dependencies())),
            );

            let dependencies = self.observed_dependencies();

            let sources = dependencies
                .iter()
                .chain(reload_dependencies.iter())
                .filter_map(|path| {
                    let module = path.to_str()?;

                    Some((module.to_owned(), self.snapshot(module)?))
                })
                .collect();

            Arc::new(Observations {
                dependencies,
                reload_dependencies,
                sources,
            })
        }))
    }

    pub(super) fn invalidate_inputs(&self) {
        self.reload_inputs.borrow_mut().take();
        self.observations.borrow_mut().take();
    }

    pub(super) fn observe(&self, path: PathBuf) {
        if self.observed_paths.borrow_mut().insert(path) {
            self.observations.borrow_mut().take();
        }
    }
}
