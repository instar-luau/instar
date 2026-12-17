use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write as _},
    path::{Path, PathBuf},
    slice,
    sync::{Arc, Mutex, Weak},
    thread,
    time::{Duration, SystemTime},
};

use reqwest::Client;
use tokio::{runtime::Builder, sync::oneshot};
use tokio_util::sync::CancellationToken;

use super::{Error, error::filesystem, mapping, metadata::Metadata};

const ADDRESS: &str = "https://instar-luau.github.io/instar";

const ROBLOX: &[&str] = &[
    "metadata.json",
    "none.d.luau",
    "local.d.luau",
    "plugin.d.luau",
    "roblox.d.luau",
];

static SHARED: Mutex<Weak<Shared>> = Mutex::new(Weak::new());

type Files = Mutex<BTreeMap<(Namespace, &'static str), Arc<Cached>>>;

pub(crate) struct Cache(Arc<Shared>);

struct Shared {
    files: Arc<Files>,
    refreshes: Mutex<BTreeMap<(Namespace, &'static str), Refresh>>,
}

struct Cached {
    sources: BTreeMap<&'static str, Arc<str>>,
    checked: SystemTime,
}

impl Default for Cache {
    fn default() -> Self {
        let mut shared = SHARED
            .lock()
            .expect("Internal error: asset cache mutex is poisoned.");

        let assets = shared.upgrade().unwrap_or_else(|| {
            let assets = Arc::new(Shared {
                files: Arc::default(),
                refreshes: Mutex::default(),
            });

            *shared = Arc::downgrade(&assets);

            assets
        });

        Self(assets)
    }
}

impl Cache {
    pub(crate) fn load(
        &self,
        namespace: Namespace,
        filename: &'static str,
        cancellation: &CancellationToken,
    ) -> Result<(PathBuf, Arc<str>), Error> {
        let directory = directory()?.join(namespace.name());
        let cached = acquire(&directory, (namespace, filename), &self.0, cancellation)?;

        Ok((
            directory.join(filename),
            Arc::clone(&cached.sources[filename]),
        ))
    }

    pub(crate) fn environment(
        &self,
        filename: &'static str,
        cancellation: &CancellationToken,
    ) -> Result<[(PathBuf, Arc<str>); 2], Error> {
        let directory = directory()?.join(Namespace::Roblox.name());

        let cached = acquire(
            &directory,
            (Namespace::Roblox, "metadata.json"),
            &self.0,
            cancellation,
        )?;

        Ok(["metadata.json", filename]
            .map(|name| (directory.join(name), Arc::clone(&cached.sources[name]))))
    }
}

#[derive(Copy, Clone, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Namespace {
    Luau,
    Roblox,
}

impl Namespace {
    fn name(self) -> &'static str {
        match self {
            Self::Luau => "luau",
            Self::Roblox => "roblox",
        }
    }
}

struct Refresh {
    cancellation: Option<oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for Refresh {
    fn drop(&mut self) {
        drop(self.cancellation.take());

        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::warn!("Asset refresh worker panicked.");
        }
    }
}

/// Download fresh published environment assets into the disk cache.
///
/// # Errors
/// Returns cache path, runtime, download, filesystem, or cancellation failures.
pub fn refresh(cancellation: &CancellationToken) -> Result<Vec<PathBuf>, Error> {
    if cancellation.is_cancelled() {
        return Err(Error::Cancelled);
    }

    let directory = directory()?;

    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(Error::Runtime)?;

    runtime.block_on(async {
        let files = Mutex::new(BTreeMap::new());
        let mut refreshed = Vec::new();

        for key in [
            (Namespace::Luau, "documentation.json"),
            (Namespace::Roblox, "documentation.json"),
            (Namespace::Roblox, "metadata.json"),
        ] {
            let directory = directory.join(key.0.name());

            tokio::select! {
                biased;
                () = cancellation.cancelled() => return Err(Error::Cancelled),
                result = download(&files, &directory, key) => { result?; },
            }

            refreshed.extend(filenames(&key).iter().map(|name| directory.join(name)));
        }

        Ok(refreshed)
    })
}

fn directory() -> Result<PathBuf, Error> {
    dirs::cache_dir()
        .map(|path| path.join("instar"))
        .ok_or_else(|| {
            filesystem(
                Path::new("instar"),
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "The operating system cache directory is unavailable.",
                ),
            )
        })
}

fn acquire(
    directory: &Path,
    key: (Namespace, &'static str),
    shared: &Shared,
    cancellation: &CancellationToken,
) -> Result<Arc<Cached>, Error> {
    if cancellation.is_cancelled() {
        return Err(Error::Cancelled);
    }

    let mut files = shared
        .files
        .lock()
        .expect("Internal error: asset cache mutex is poisoned.");

    if !files.contains_key(&key) {
        drop(files);
        let disk = read(directory, key);

        files = shared
            .files
            .lock()
            .expect("Internal error: asset cache mutex is poisoned.");

        match disk {
            Ok(Some(cached)) => {
                files.entry(key).or_insert_with(|| Arc::new(cached));
            }

            Ok(None) => {}

            Err(error)
                if matches!(&error, Error::Data { .. } | Error::Invalid { .. })
                    || (key == (Namespace::Roblox, "metadata.json")
                        && matches!(&error, Error::Filesystem { source, .. }
                            if source.kind() == io::ErrorKind::InvalidData)) =>
            {
                tracing::warn!(%error, "Could not validate cached assets; downloading replacements.");
            }

            Err(error) => return Err(error),
        }
    }

    if let Some(cached) = files.get(&key) {
        let cached = Arc::clone(cached);

        let expired = cached
            .checked
            .elapsed()
            .map_or(true, |age| age >= Duration::from_hours(12));

        drop(files);

        if expired {
            let mut refreshes = shared
                .refreshes
                .lock()
                .expect("Internal error: asset refresh mutex is poisoned.");

            if refreshes.get(&key).is_none_or(|refresh| {
                refresh
                    .thread
                    .as_ref()
                    .is_none_or(thread::JoinHandle::is_finished)
            }) {
                match update(directory.to_owned(), key, Arc::clone(&shared.files)) {
                    Ok(refresh) => {
                        refreshes.insert(key, refresh);
                    }

                    Err(error) => tracing::warn!(%error, "Could not start asset refresh."),
                }
            }
        }

        return Ok(cached);
    }

    drop(files);

    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(Error::Runtime)?;

    runtime.block_on(async {
        tokio::select! {
            biased;
            () = cancellation.cancelled() => Err(Error::Cancelled),
            result = download(&shared.files, directory, key) => result,
        }
    })
}

fn update(
    directory: PathBuf,
    key: (Namespace, &'static str),
    files: Arc<Files>,
) -> io::Result<Refresh> {
    let (cancellation, cancelled) = oneshot::channel();

    let thread = thread::Builder::new()
        .name(format!("{} {}", key.0.name(), key.1))
        .spawn(move || {
            let result = Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(Error::Runtime)
                .and_then(|runtime| {
                    runtime.block_on(async {
                        tokio::select! {
                            biased;
                            _ = cancelled => Ok(()),
                            result = download(&files, &directory, key) => result.map(|_| ()),
                        }
                    })
                });

            if let Err(error) = result {
                tracing::warn!(%error, "Could not refresh cached asset.");
            }
        })?;

    Ok(Refresh {
        cancellation: Some(cancellation),
        thread: Some(thread),
    })
}

async fn download(
    files: &Files,
    directory: &Path,
    key: (Namespace, &'static str),
) -> Result<Arc<Cached>, Error> {
    fs::create_dir_all(directory).map_err(|source| filesystem(directory, source))?;

    let client = Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|source| Error::Download {
            address: ADDRESS.to_owned(),
            source,
        })?;

    let mut staged = Vec::new();
    let mut sources = BTreeMap::new();

    for &name in filenames(&key) {
        let path = directory.join(name);

        let mut file = tempfile::NamedTempFile::new_in(directory)
            .map_err(|source| filesystem(&path, source))?;

        let url = format!("{ADDRESS}/{}/{name}", key.0.name());

        let failure = |source| Error::Download {
            address: url.clone(),
            source,
        };

        let mut response = client
            .get(&url)
            .send()
            .await
            .map_err(failure)?
            .error_for_status()
            .map_err(failure)?;

        while let Some(chunk) = response.chunk().await.map_err(failure)? {
            file.write_all(&chunk)
                .map_err(|source| filesystem(&path, source))?;
        }

        let source = fs::read_to_string(file.path()).map_err(|source| filesystem(&path, source))?;

        sources.insert(name, Arc::from(source));
        staged.push((path, file));
    }

    validate(key, &sources)?;

    let publication = if staged.len() > 1 {
        let lock = publication(directory)?;

        lock.set_len(1)
            .and_then(|()| lock.sync_all())
            .map_err(|source| filesystem(directory, source))?;

        Some(lock)
    } else {
        None
    };

    let checked = SystemTime::now();

    for (path, file) in staged {
        file.as_file()
            .set_modified(checked)
            .and_then(|()| file.as_file().sync_all())
            .map_err(|source| filesystem(&path, source))?;

        file.persist(&path)
            .map_err(|error| filesystem(&path, error.error))?;
    }

    if let Some(lock) = &publication {
        lock.set_len(0)
            .and_then(|()| lock.sync_all())
            .map_err(|source| filesystem(directory, source))?;
    }

    let mut files = files
        .lock()
        .expect("Internal error: asset cache mutex is poisoned.");

    if let Some(previous) = files.get(&key) {
        for (name, source) in &mut sources {
            if let Some(cached) = previous.sources.get(name)
                && cached == source
            {
                *source = Arc::clone(cached);
            }
        }
    }

    let cached = Arc::new(Cached { sources, checked });
    files.insert(key, Arc::clone(&cached));

    Ok(cached)
}

fn filenames<'key>(key: &'key (Namespace, &'static str)) -> &'key [&'static str] {
    if *key == (Namespace::Roblox, "metadata.json") {
        ROBLOX
    } else {
        slice::from_ref(&key.1)
    }
}

fn validate(
    key: (Namespace, &'static str),
    sources: &BTreeMap<&'static str, Arc<str>>,
) -> Result<(), Error> {
    if key != (Namespace::Roblox, "metadata.json") {
        return Ok(());
    }

    let metadata: Metadata = mapping::parse(&sources["metadata.json"], "Roblox metadata")?;

    let definitions = sources
        .iter()
        .filter_map(|(name, source)| {
            name.strip_suffix(".d.luau")
                .map(|name| (name.to_owned(), source.as_ref()))
        })
        .collect();

    metadata.validate(&definitions)
}

fn publication(directory: &Path) -> Result<File, Error> {
    let path = directory.join("environment.lock");

    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|source| filesystem(&path, source))?;

    file.lock().map_err(|source| filesystem(&path, source))?;

    Ok(file)
}

fn read(directory: &Path, key: (Namespace, &'static str)) -> Result<Option<Cached>, Error> {
    let group = filenames(&key);

    let _publication = if group.len() > 1 {
        if !directory
            .try_exists()
            .map_err(|source| filesystem(directory, source))?
        {
            return Ok(None);
        }

        let lock = publication(directory)?;

        if lock
            .metadata()
            .map_err(|source| filesystem(directory, source))?
            .len()
            != 0
        {
            return Ok(None);
        }

        Some(lock)
    } else {
        None
    };

    let mut sources = BTreeMap::new();
    let mut checked: Option<SystemTime> = None;

    for &name in group {
        let path = directory.join(name);

        let file = match File::open(&path) {
            Ok(file) => file,
            Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(filesystem(&path, source)),
        };

        let modified = file
            .metadata()
            .and_then(|metadata| metadata.modified())
            .map_err(|source| filesystem(&path, source))?;

        let source = io::read_to_string(file).map_err(|source| filesystem(&path, source))?;

        sources.insert(name, Arc::from(source));
        checked = Some(checked.map_or(modified, |checked| checked.min(modified)));
    }

    validate(key, &sources)?;

    Ok(Some(Cached {
        sources,
        checked: checked.expect("Internal error: asset group is empty."),
    }))
}
