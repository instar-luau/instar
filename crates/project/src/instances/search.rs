use std::path::{Path, PathBuf};

use rayon::iter::{IntoParallelIterator as _, ParallelIterator as _};

use super::rules::is_project;

use crate::{
    Error,
    disk::{Disk, Kind},
    settings::{Levels, Status},
};

pub(crate) fn search(disk: &Disk, levels: &Levels) -> Result<Vec<PathBuf>, Error> {
    let mut projects = below(disk, levels, disk.root())?;
    projects.sort_unstable();

    Ok(projects)
}

fn below(disk: &Disk, levels: &Levels, directory: &Path) -> Result<Vec<PathBuf>, Error> {
    let listing = disk.list(directory)?.unwrap_or_default();
    let is_hidden = |name: &str, status: Status| name.starts_with('.') && !status.is_kept;
    let mut projects = Vec::new();
    let mut directories = Vec::new();

    for (name, kind) in listing.iter() {
        let path = directory.join(name);

        match kind {
            Kind::File if is_project(&path) => {
                let status = levels.status(disk, &path, false)?;

                if !status.is_ignored() && !is_hidden(name, status) {
                    projects.push(path);
                }
            }

            Kind::Directory if !levels.is_shallow() => {
                let status = levels.folder(disk, &path)?;

                if (!status.is_ignored() || levels.has_exceptions(disk, &path)?)
                    && !is_hidden(name, status)
                {
                    directories.push(path);
                }
            }

            Kind::File | Kind::Directory | Kind::Link => {}
        }
    }

    let found = directories
        .into_par_iter()
        .map(|directory| below(disk, levels, &directory))
        .collect::<Result<Vec<_>, _>>()?;

    projects.extend(found.into_iter().flatten());

    Ok(projects)
}
