use std::{
    borrow::Cow,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(crate) struct Moves(Vec<(PathBuf, PathBuf)>);

impl Moves {
    pub(crate) fn new(moves: &[(PathBuf, PathBuf)]) -> Self {
        Self(moves.to_vec())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn after<'path>(&self, path: &'path Path) -> Cow<'path, Path> {
        self.0
            .iter()
            .filter(|(old, _)| path.starts_with(old))
            .max_by_key(|(old, _)| old.as_os_str().len())
            .and_then(|(old, new)| replaced(path, old, new))
            .map_or(Cow::Borrowed(path), Cow::Owned)
    }

    pub(crate) fn before<'path>(&self, path: &'path Path) -> Option<Cow<'path, Path>> {
        self.0
            .iter()
            .filter_map(|(old, new)| replaced(path, new, old))
            .find(|origin| *self.after(origin) == *path)
            .map(Cow::Owned)
            .or_else(|| (*self.after(path) == *path).then_some(Cow::Borrowed(path)))
    }

    pub(crate) fn arrivals(&self, directory: &Path) -> impl Iterator<Item = &Path> {
        self.0
            .iter()
            .map(|(_, new)| new.as_path())
            .filter(move |new| *new != directory && new.starts_with(directory))
    }

    pub(crate) fn affects(&self, path: &Path) -> bool {
        self.moves_with(path)
            || self
                .0
                .iter()
                .any(|(old, new)| old.starts_with(path) || new.starts_with(path))
    }

    pub(crate) fn moves_with(&self, path: &Path) -> bool {
        self.0
            .iter()
            .any(|(old, new)| path.starts_with(old) || path.starts_with(new))
    }
}

fn replaced(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(from).ok()?;

    Some(if rest.as_os_str().is_empty() {
        to.to_owned()
    } else {
        to.join(rest)
    })
}
