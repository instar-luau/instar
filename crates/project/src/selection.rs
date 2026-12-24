use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobMatcher, escape};
use rayon::iter::{IntoParallelIterator as _, ParallelIterator as _};

use super::{
    Error,
    disk::Disk,
    paths::{is_source, join, text},
    settings::{Levels, Purpose},
};

const WILDCARDS: [char; 4] = ['*', '?', '[', '{'];

pub(crate) fn select(
    disk: &Disk,
    levels: &Levels,
    inputs: &[PathBuf],
    purpose: Purpose,
) -> Result<Vec<PathBuf>, Error> {
    let walk = |directory: &Path, pattern: Option<&GlobMatcher>| -> Result<Vec<PathBuf>, Error> {
        disk.files(directory)?
            .into_par_iter()
            .filter(|path| is_source(path) && pattern.is_none_or(|pattern| pattern.is_match(path)))
            .filter_map(|path| {
                is_selected(disk, levels, &path, purpose)
                    .map(|is_selected| is_selected.then_some(path))
                    .transpose()
            })
            .collect()
    };

    let mut selected = Vec::new();

    if inputs.is_empty() {
        selected = walk(disk.root(), None)?;
    }

    let mut files = Vec::new();

    for input in inputs {
        let path = join(disk.root(), input);

        match disk.find(&path)? {
            Some(found) if found.is_directory => {
                selected.extend(walk(&found.path, None)?);
            }

            Some(found) if is_source(&found.path) => files.push(found.path),

            Some(_) => {
                return Err(Error::Path {
                    path,
                    reason: "Expected a `.luau` or `.lua` file.",
                });
            }

            None if text(&path)?.contains(WILDCARDS) => {
                let (directory, pattern) = pattern(&path)?;

                if let Some(found) = disk.find(&directory)?.filter(|found| found.is_directory) {
                    selected.extend(walk(&found.path, Some(&pattern))?);
                }
            }

            None => {
                return Err(Error::Path {
                    path,
                    reason: "This does not exist.",
                });
            }
        }
    }

    for path in files {
        let is_named = matches!(purpose, Purpose::Check | Purpose::Format | Purpose::Lint);

        if is_named || is_selected(disk, levels, &path, purpose)? {
            selected.push(path);
        }
    }

    selected.sort_unstable();
    selected.dedup();

    Ok(selected)
}

pub(crate) fn is_selected(
    disk: &Disk,
    levels: &Levels,
    path: &Path,
    purpose: Purpose,
) -> Result<bool, Error> {
    Ok(levels.status(disk, path, false)?.allows(purpose))
}

fn pattern(path: &Path) -> Result<(PathBuf, GlobMatcher), Error> {
    let is_plain = |name: &&std::ffi::OsStr| !name.to_string_lossy().contains(WILDCARDS);
    let directory: PathBuf = path.iter().take_while(is_plain).collect();
    let remainder: PathBuf = path.iter().skip_while(is_plain).collect();

    let pattern = Path::new(&escape(&text(&directory)?)).join(remainder);

    let pattern = GlobBuilder::new(&text(&pattern)?)
        .literal_separator(true)
        .build()?
        .compile_matcher();

    Ok((directory, pattern))
}
