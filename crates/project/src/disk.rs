use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, FileType},
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use instar_syntax::File;

use rayon::{
    iter::{IntoParallelIterator as _, ParallelIterator as _},
    slice::ParallelSliceMut as _,
};

use super::{
    Error,
    memo::Memo,
    moves::Moves,
    paths::{canonical, failure, is_missing, join, name},
};

const REPOSITORY: &str = ".git";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    File,
    Directory,
    Link,
}

impl From<FileType> for Kind {
    fn from(kind: FileType) -> Self {
        if kind.is_dir() {
            Self::Directory
        } else if kind.is_symlink() {
            Self::Link
        } else {
            Self::File
        }
    }
}

type Names = Vec<(Box<str>, Kind)>;

#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Listing(Names);

impl Listing {
    fn new(mut entries: Names) -> Self {
        entries.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));

        Self(entries)
    }

    pub(crate) fn names(&self) -> &[(Box<str>, Kind)] {
        &self.0
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&str, Kind)> {
        self.0.iter().map(|(name, kind)| (&**name, *kind))
    }

    pub(crate) fn get(&self, name: &str) -> Option<(&str, Kind)> {
        let entry = match self.0.binary_search_by(|(other, _)| (**other).cmp(name)) {
            Ok(index) => self.0.get(index),

            Err(_) if cfg!(any(windows, target_os = "macos")) => self
                .0
                .iter()
                .find(|(other, _)| other.eq_ignore_ascii_case(name)),

            Err(_) => None,
        };

        entry.map(|(name, kind)| (&**name, *kind))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Found {
    pub(crate) path: PathBuf,
    pub(crate) is_directory: bool,
}

type Text = Result<Arc<str>, Arc<io::Error>>;

#[derive(Clone)]
pub(crate) struct Disk {
    root: Arc<Path>,
    open: Arc<BTreeMap<PathBuf, File>>,
    listings: Arc<Memo<PathBuf, Option<Arc<Listing>>>>,

    texts: Arc<Memo<PathBuf, Text>>,

    found: Arc<Memo<PathBuf, Option<Found>>>,

    moves: Arc<Moves>,
}

impl Disk {
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            root: root.into(),
            open: Arc::default(),
            listings: Arc::default(),
            texts: Arc::default(),
            found: Arc::default(),
            moves: Arc::default(),
        }
    }

    pub(crate) fn moved(&self, moves: &[(PathBuf, PathBuf)]) -> Self {
        let moves = Moves::new(moves);

        Self {
            root: Arc::clone(&self.root),
            open: Arc::new(
                self.open
                    .iter()
                    .map(|(path, file)| (moves.after(path).into_owned(), file.clone()))
                    .collect(),
            ),
            listings: self.listings.retained(|path, _| !moves.affects(path)),
            texts: self.texts.retained(|path, _| !moves.moves_with(path)),
            found: self.found.retained(|path, found| {
                !moves.moves_with(path)
                    && found
                        .as_ref()
                        .is_none_or(|found| !moves.moves_with(&found.path))
            }),
            moves: Arc::new(moves),
        }
    }

    pub(crate) fn place<'path>(&self, path: &'path Path) -> Cow<'path, Path> {
        self.moves.after(path)
    }

    pub(crate) fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        let path = self.moves.before(path).ok_or(io::ErrorKind::NotFound)?;

        fs::read(path)
    }

    pub(crate) fn read_text(&self, path: &Path) -> io::Result<String> {
        let path = self.moves.before(path).ok_or(io::ErrorKind::NotFound)?;

        fs::read_to_string(path)
    }

    fn look_up(&self, path: &Path) -> Result<Option<Found>, Error> {
        let Some(path) = self.moves.before(path) else {
            return Ok(None);
        };

        Ok(canonical(&path)?.map(|path| Found {
            is_directory: path.is_dir(),
            path: self.place(&path).into_owned(),
        }))
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn open_files(&self) -> &BTreeMap<PathBuf, File> {
        &self.open
    }

    pub(crate) fn list(&self, directory: &Path) -> Result<Option<Arc<Listing>>, Error> {
        self.listings
            .try_get_or_insert(directory, || self.load(directory))
    }

    fn load(&self, directory: &Path) -> Result<Option<Arc<Listing>>, Error> {
        let mut names = self.names(directory)?;

        for path in self.moves.arrivals(directory) {
            let Some(name) = path
                .strip_prefix(directory)
                .ok()
                .and_then(|rest| rest.iter().next()?.to_str())
            else {
                continue;
            };

            let names = names.get_or_insert_default();
            let path = directory.join(name);

            let kind = match self.moves.before(&path) {
                Some(origin) => fs::symlink_metadata(origin)
                    .map_or(Kind::Directory, |metadata| metadata.file_type().into()),

                None => Kind::Directory,
            };

            names.retain(|(other, _)| **other != *name);
            names.push((name.into(), kind));
        }

        Ok(names.map(|names| Arc::new(self.listing(directory, names))))
    }

    fn names(&self, directory: &Path) -> Result<Option<Names>, Error> {
        let Some(origin) = self.moves.before(directory) else {
            return Ok(None);
        };

        let entries = match fs::read_dir(&origin) {
            Ok(entries) => entries,
            Err(error) if is_missing(&error) => return Ok(None),
            Err(error) => return Err(failure(directory)(error)),
        };

        let mut names = Vec::new();
        let has_moves = !self.moves.is_empty();

        for entry in entries {
            let entry = entry.map_err(failure(directory))?;

            match entry.file_name().into_string() {
                Ok(name) if name == REPOSITORY => {}

                Ok(name) => {
                    if !has_moves || *self.place(&origin.join(&name)) == *directory.join(&name) {
                        let kind = entry.file_type().map_err(failure(directory))?;

                        names.push((name.into(), kind.into()));
                    }
                }

                Err(name) => skip(&directory.join(name)),
            }
        }

        Ok(Some(names))
    }

    fn listing(&self, directory: &Path, mut names: Names) -> Listing {
        for path in self.open.keys() {
            if path.parent() == Some(directory) {
                let name = name(path);

                if !names.iter().any(|(other, _)| **other == *name) {
                    names.push((name.into(), Kind::File));
                }
            }
        }

        Listing::new(names)
    }

    pub(crate) fn find(&self, path: &Path) -> Result<Option<Found>, Error> {
        if let Some(parent) = path.parent()
            && let Some(Some(listing)) = self.listings.get(parent)
        {
            return self.entry(parent, &listing, name(path));
        }

        let path = join(&self.root, path);

        if *path == *self.root {
            return Ok(Some(Found {
                path,
                is_directory: true,
            }));
        }

        let Some(parent) = path
            .parent()
            .filter(|parent| parent.starts_with(&self.root))
        else {
            if self.open.contains_key(&path) {
                return Ok(Some(Found {
                    path,
                    is_directory: false,
                }));
            }

            return self
                .found
                .try_get_or_insert(path.as_path(), || self.look_up(&path));
        };

        let Some(parent) = self.find(parent)?.filter(|parent| parent.is_directory) else {
            return Ok(None);
        };

        let listing = self.list(&parent.path)?.unwrap_or_default();

        self.entry(&parent.path, &listing, name(&path))
    }

    pub(crate) fn entry(
        &self,
        directory: &Path,
        listing: &Listing,
        name: &str,
    ) -> Result<Option<Found>, Error> {
        let Some((name, kind)) = listing.get(name) else {
            let path = directory.join(name);
            let is_open = self.open.keys().any(|open| open.starts_with(&path));

            return Ok(is_open.then(|| Found {
                is_directory: !self.open.contains_key(&path),
                path,
            }));
        };

        let path = directory.join(name);

        if kind == Kind::Link && !self.open.contains_key(&path) {
            return self
                .found
                .try_get_or_insert(path.as_path(), || self.look_up(&path));
        }

        Ok(Some(Found {
            path,
            is_directory: kind == Kind::Directory,
        }))
    }

    pub(crate) fn identify(&self, path: &Path) -> Result<PathBuf, Error> {
        if let Some(found) = self.find(path)? {
            return Ok(found.path);
        }

        let path = join(&self.root, path);

        match path.parent() {
            Some(parent) => Ok(self.identify(parent)?.join(name(&path))),
            None => Ok(path),
        }
    }

    pub(crate) fn find_file(&self, path: &Path) -> Result<Option<PathBuf>, Error> {
        Ok(self
            .find(path)?
            .filter(|found| !found.is_directory)
            .map(|found| found.path))
    }

    pub(crate) fn text(&self, path: &Path) -> Result<Arc<str>, Error> {
        if let Some(file) = self.open.get(path) {
            return Ok(Arc::clone(file.text()));
        }

        self.texts
            .try_get_or_insert(path, || {
                Ok::<_, Error>(self.read_text(path).map(Arc::from).map_err(Arc::new))
            })?
            .map_err(|error| failure(path)(io::Error::new(error.kind(), error)))
    }

    pub(crate) fn files(&self, directory: &Path) -> Result<Vec<PathBuf>, Error> {
        let mut files = self.below(directory)?;
        files.par_sort_unstable();

        Ok(files)
    }

    fn below(&self, directory: &Path) -> Result<Vec<PathBuf>, Error> {
        let mut files = Vec::new();
        let mut directories = Vec::new();

        for (name, kind) in self.list(directory)?.unwrap_or_default().iter() {
            match kind {
                Kind::File => files.push(directory.join(name)),
                Kind::Directory => directories.push(directory.join(name)),
                Kind::Link => {}
            }
        }

        let below = directories
            .into_par_iter()
            .map(|directory| self.below(&directory))
            .collect::<Result<Vec<_>, _>>()?;

        files.extend(below.into_iter().flatten());

        Ok(files)
    }

    pub(crate) fn edit(&self, path: &Path, file: Option<File>) -> Result<Self, Error> {
        let has_same_names = file.is_some() == self.open.contains_key(path);
        let mut open = BTreeMap::clone(&self.open);

        match file {
            Some(file) => open.insert(path.to_owned(), file),
            None => open.remove(path),
        };

        let edited = Self {
            open: Arc::new(open),
            texts: self.texts.retained(|other, _| other != path),
            ..self.clone()
        };

        if has_same_names {
            return Ok(edited);
        }

        edited.refresh(path.parent().map(Path::to_owned).into_iter().collect())
    }

    pub(crate) fn change(&self, paths: &[PathBuf]) -> Result<Self, Error> {
        let paths: HashSet<&Path> = paths.iter().map(PathBuf::as_path).collect();

        let is_affected = |path: &Path| path.ancestors().any(|ancestor| paths.contains(ancestor));

        let changed = Self {
            texts: self.texts.retained(|path, known| {
                !is_affected(path)
                    || known.as_ref().is_ok_and(|text| {
                        self.read(path)
                            .is_ok_and(|current| current == text.as_bytes())
                    })
            }),

            found: self.found.retained(|path, known| {
                !is_affected(path) || self.look_up(path).is_ok_and(|current| current == *known)
            }),

            ..self.clone()
        };

        let parents = paths.iter().filter_map(|path| path.parent());

        let listed = self
            .listings
            .keys()
            .filter(|directory| is_affected(directory));

        changed.refresh(parents.map(Path::to_owned).chain(listed).collect())
    }

    fn refresh(mut self, directories: HashSet<PathBuf>) -> Result<Self, Error> {
        let mut changes = HashMap::new();

        for directory in directories {
            let Some(previous) = self.listings.get(&directory) else {
                continue;
            };

            let current = self.load(&directory)?;

            if current != previous {
                changes.insert(directory, current);
            }
        }

        self.listings = self
            .listings
            .retained(|directory, _| !changes.contains_key(directory));

        for (directory, listing) in changes {
            self.listings.insert(directory, listing);
        }

        Ok(self)
    }

    pub(crate) fn is_same(&self, other: &Self) -> bool {
        self.has_same_names(other)
            && Arc::ptr_eq(&self.open, &other.open)
            && Arc::ptr_eq(&self.texts, &other.texts)
            && Arc::ptr_eq(&self.found, &other.found)
    }

    pub(crate) fn has_same_names(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.listings, &other.listings)
    }

    pub(crate) fn outside(&self) -> Vec<PathBuf> {
        let mut paths: Vec<_> = self.found.keys().collect();
        paths.extend(self.listings.keys());
        paths.extend(self.texts.keys());
        paths.retain(|path| !path.starts_with(&self.root));
        paths.sort_unstable();
        paths.dedup();

        paths
    }
}

fn skip(path: &Path) {
    tracing::warn!(path = %path.display(), "Skipping a name that is not valid UTF-8.");
}
