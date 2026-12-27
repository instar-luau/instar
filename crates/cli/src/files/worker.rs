use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use eyre::Result;
use instar_assets::Library;
use rayon::iter::{IntoParallelRefIterator as _, ParallelIterator as _};

use super::Change;

use crate::{
    arguments::Operation,
    finding::Finding,
    output::{Progress, Terminal},
    replacement::replace,
};

pub(crate) struct Worker<'arguments> {
    pub(crate) operation: &'arguments Operation,

    pub(crate) stdin: Option<PathBuf>,

    pub(crate) library: Library,
}

impl Worker<'_> {
    pub(crate) fn process(
        &self,
        terminal: &Terminal,
        action: &'static str,
        files: &[PathBuf],
        run: impl Fn(&Path) -> Result<(Vec<Finding>, Option<Change>)> + Sync,
    ) -> (Vec<Finding>, Vec<Change>) {
        let completed = Arc::new(AtomicUsize::new(0));

        let _progress = {
            let completed = Arc::clone(&completed);
            let total = files.len();

            Progress::new(terminal, action, "files", move || {
                (completed.load(Ordering::Relaxed), total)
            })
        };

        let results: Vec<_> = files
            .par_iter()
            .map(|path| {
                let result = run(path)
                    .and_then(|(findings, change)| Ok((findings, self.publish(path, change)?)));

                completed.fetch_add(1, Ordering::Relaxed);

                result.unwrap_or_else(|error| (vec![Finding::failure(error.as_ref())], None))
            })
            .collect();

        let mut findings = Vec::new();
        let mut changes = Vec::new();

        for (found, change) in results {
            findings.extend(found);
            changes.extend(change);
        }

        (findings, changes)
    }

    fn publish(&self, path: &PathBuf, change: Option<Change>) -> Result<Option<Change>> {
        let is_stdin = self.stdin.as_ref() == Some(path);
        let change = change.filter(|change| is_stdin || change.is_effective());

        if let Some(change) = &change
            && !is_stdin
            && !self.operation.should_list()
            && !self.operation.should_preview()
        {
            replace(path, Some(&change.before), &change.after).map_err(|source| {
                instar_project::Error::Filesystem {
                    path: path.clone(),
                    source,
                }
            })?;
        }

        Ok(change)
    }
}
