use std::{
    fs, iter,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use ignore::gitignore::{Gitignore, GitignoreBuilder};

use super::{Error, disk::Disk, memo::Memo, verdict::Verdict};

pub(crate) const NAMES: [&str; 2] = [".ignore", ".gitignore"];

pub(crate) struct Folder {
    outer: Option<Arc<Self>>,
    matchers: [Option<Gitignore>; 3],
}

#[derive(Default)]
pub(crate) struct Ignores {
    global: OnceLock<Gitignore>,
    top: OnceLock<PathBuf>,
    folders: Memo<PathBuf, Option<Arc<Folder>>>,
}

impl Ignores {
    pub(crate) fn folder(
        &self,
        disk: &Disk,
        directory: &Path,
    ) -> Result<Option<Arc<Folder>>, Error> {
        self.folders.try_get_or_insert(directory, || {
            let outer = match directory.parent() {
                Some(parent) if *directory != **self.top(disk) => self.folder(disk, parent)?,
                _ => None,
            };

            let listing = if directory.starts_with(disk.root()) {
                Some(disk.list(directory)?.unwrap_or_default())
            } else {
                None
            };

            let [plain, git] = NAMES.map(|name| {
                let is_absent = listing
                    .as_ref()
                    .is_some_and(|listing| listing.get(name).is_none());

                if is_absent {
                    return None;
                }

                let path = directory.join(name);
                let bytes = disk.read(&path).ok()?;

                parse(directory, &path, &String::from_utf8_lossy(&bytes))
            });

            let matchers = [plain, git, exclusions(directory)];

            if matchers.iter().all(Option::is_none) {
                return Ok(outer);
            }

            Ok(Some(Arc::new(Folder { outer, matchers })))
        })
    }

    fn top(&self, disk: &Disk) -> &PathBuf {
        self.top.get_or_init(|| {
            disk.root()
                .ancestors()
                .find(|directory| directory.join(".git").exists())
                .unwrap_or_else(|| disk.root())
                .to_owned()
        })
    }

    pub(crate) fn decide<'rules>(
        &'rules self,
        disk: &Disk,
        folder: Option<&'rules Folder>,
        path: &Path,
        is_directory: bool,
    ) -> Option<Verdict<'rules>> {
        let folders = || iter::successors(folder, |folder| folder.outer.as_deref());

        let global = self
            .global
            .get_or_init(|| GitignoreBuilder::new(disk.root()).build_global().0);

        (0..=NAMES.len())
            .flat_map(|position| {
                folders().filter_map(move |folder| folder.matchers[position].as_ref())
            })
            .chain(iter::once(global))
            .find_map(|matcher| Verdict::new(&matcher.matched(path, is_directory)))
    }
}

fn parse(directory: &Path, path: &Path, text: &str) -> Option<Gitignore> {
    let mut builder = GitignoreBuilder::new(directory);

    for line in text.trim_start_matches('\u{feff}').lines() {
        if let Err(error) = builder.add_line(Some(path.to_owned()), line) {
            tracing::debug!(path = %path.display(), %error, "Skipping an ignore rule.");
        }
    }

    builder.build().ok()
}

fn exclusions(directory: &Path) -> Option<Gitignore> {
    let path = repository(directory)?.join("info/exclude");
    let text = fs::read_to_string(&path).ok()?;

    parse(directory, &path, &text)
}

fn repository(directory: &Path) -> Option<PathBuf> {
    let path = directory.join(".git");

    if fs::metadata(&path).ok()?.is_dir() {
        return Some(path);
    }

    let link = fs::read_to_string(path).ok()?;
    let linked = directory.join(link.lines().next()?.strip_prefix("gitdir: ")?);
    let shared = fs::read_to_string(linked.join("commondir")).ok()?;

    Some(linked.join(shared.trim_end()))
}
