use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    io::{self, Write as _},
    ops::Range,
    path::{Path, PathBuf},
    slice,
    sync::{Arc, Mutex, OnceLock, Weak},
    thread,
    time::{Duration, SystemTime},
};

use reqwest::Client;
use serde_json::{Value, value::RawValue};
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
    catalog: OnceLock<HashMap<String, Article>>,
}

struct Article {
    range: Range<usize>,
    value: OnceLock<Arc<Value>>,
}

impl Cached {
    fn catalog(&self, path: &Path) -> Result<&HashMap<String, Article>, Error> {
        if let Some(catalog) = self.catalog.get() {
            return Ok(catalog);
        }

        let source = &self.sources["documentation.json"];

        let entries: HashMap<String, &RawValue> =
            serde_json::from_str(source).map_err(|source| Error::Data {
                input: path.display().to_string(),
                source,
            })?;

        Ok(self.catalog.get_or_init(|| {
            entries
                .into_iter()
                .map(|(name, raw)| {
                    let text = raw.get();
                    let start = text.as_ptr().addr() - source.as_ptr().addr();

                    (
                        name,
                        Article {
                            range: start..start + text.len(),
                            value: OnceLock::new(),
                        },
                    )
                })
                .collect()
        }))
    }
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
    pub(crate) fn documentation(
        &self,
        namespace: Namespace,
        symbol: &str,
        cancellation: &CancellationToken,
    ) -> Result<Option<Arc<Value>>, Error> {
        let directory = directory()?.join(namespace.name());

        let cached = acquire(
            &directory,
            (namespace, "documentation.json"),
            &self.0,
            cancellation,
        )?;

        let path = directory.join("documentation.json");

        let Some(article) = cached.catalog(&path)?.get(symbol) else {
            return Ok(None);
        };

        if let Some(value) = article.value.get() {
            return Ok(Some(Arc::clone(value)));
        }

        let raw = &cached.sources["documentation.json"][article.range.clone()];

        let value = serde_json::from_str(raw).map_err(|source| Error::Data {
            input: path.display().to_string(),
            source,
        })?;

        Ok(Some(Arc::clone(
            article.value.get_or_init(|| Arc::new(value)),
        )))
    }

    pub(crate) fn index(&self, namespace: Namespace) -> Result<(), Error> {
        let directory = directory()?.join(namespace.name());

        if let Some(cached) = local(&directory, (namespace, "documentation.json"), &self.0)? {
            cached.catalog(&directory.join("documentation.json"))?;
        }

        Ok(())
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

/// Redownload published assets even when cached.
///
/// # Errors
/// Cancellation, unavailable cache, runtime, download or write failure.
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
                result = download(&files, &directory, key, true) => { result?; },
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

fn local(
    directory: &Path,
    key: (Namespace, &'static str),
    shared: &Shared,
) -> Result<Option<Arc<Cached>>, Error> {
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

    Ok(files.get(&key).cloned())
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

    if let Some(cached) = local(directory, key, shared)? {
        let expired = cached
            .checked
            .elapsed()
            .map_or(true, |age| age >= Duration::from_hours(12));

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

    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(Error::Runtime)?;

    runtime.block_on(async {
        tokio::select! {
            biased;
            () = cancellation.cancelled() => Err(Error::Cancelled),
            result = download(&shared.files, directory, key, false) => result,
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
                            result = download(&files, &directory, key, true) => result.map(|_| ()),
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
    should_refresh: bool,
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

    let lock = publication(directory)?;
    let is_group = staged.len() > 1;

    if is_group {
        lock.set_len(1)
            .and_then(|()| lock.sync_all())
            .map_err(|source| filesystem(directory, source))?;
    } else if !should_refresh && let Some(cached) = read_files(directory, key)? {
        let mut files = files
            .lock()
            .expect("Internal error: asset cache mutex is poisoned.");

        return Ok(Arc::clone(
            files.entry(key).or_insert_with(|| Arc::new(cached)),
        ));
    }

    let checked = SystemTime::now();

    for (path, file) in staged {
        file.as_file()
            .set_modified(checked)
            .and_then(|()| file.as_file().sync_all())
            .map_err(|source| filesystem(&path, source))?;

        file.persist(&path)
            .map_err(|error| filesystem(&path, error.error))?;
    }

    if is_group {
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

    let cached = Arc::new(Cached {
        sources,
        checked,
        catalog: OnceLock::new(),
    });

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
    if !directory
        .try_exists()
        .map_err(|source| filesystem(directory, source))?
    {
        return Ok(None);
    }

    let lock = publication(directory)?;

    if filenames(&key).len() > 1
        && lock
            .metadata()
            .map_err(|source| filesystem(directory, source))?
            .len()
            != 0
    {
        return Ok(None);
    }

    read_files(directory, key)
}

fn read_files(directory: &Path, key: (Namespace, &'static str)) -> Result<Option<Cached>, Error> {
    let mut sources = BTreeMap::new();
    let mut checked: Option<SystemTime> = None;

    for &name in filenames(&key) {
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
        catalog: OnceLock::new(),
        checked: checked.expect("Internal error: asset group is empty."),
    }))
}
