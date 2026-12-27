use std::path::{Path, PathBuf};

use super::{
    Error,
    disk::{Disk, Kind},
    paths::name,
    settings::Levels,
};

const ENTRIES: [&str; 2] = ["init.luau", "init.lua"];

pub(crate) fn dependency(
    disk: &Disk,
    levels: &Levels,
    module: &Path,
) -> Result<Option<PathBuf>, Error> {
    let mut outermost = None;

    for directory in module.ancestors().skip(1) {
        if !directory.starts_with(disk.root()) || !levels.folder(disk, directory)?.is_ignored() {
            break;
        }

        outermost = Some(directory.to_owned());
    }

    Ok(outermost)
}

pub(crate) fn boundary(
    disk: &Disk,
    dependency: &Path,
    module: &Path,
) -> Result<Option<PathBuf>, Error> {
    let mut directories: Vec<_> = module
        .ancestors()
        .skip(1)
        .take_while(|directory| directory.starts_with(dependency))
        .collect();

    directories.reverse();

    for (index, directory) in directories.iter().enumerate() {
        if name(directory).starts_with(['.', '_']) {
            let inner = directories.get(index + 1).unwrap_or(directory);

            return Ok(Some(inner.to_path_buf()));
        }

        let listing = disk.list(directory)?.unwrap_or_default();

        let has_entry = ENTRIES.into_iter().any(|entry| {
            listing
                .get(entry)
                .is_some_and(|(_, kind)| kind != Kind::Directory)
        });

        if has_entry {
            let is_entry = module.parent() == Some(*directory) && ENTRIES.contains(&name(module));

            return Ok((!is_entry).then(|| directory.to_path_buf()));
        }
    }

    Ok(None)
}
