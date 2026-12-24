use std::{
    collections::HashSet,
    error,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};

use instar_lint::Symbols;
use instar_project::{Classes, Project, Security};
use instar_types::{Assets, Roblox};

use super::{
    Error, Names,
    catalog::{Catalog, Documentation, local},
    derived::Derived,
    names::names,
    profile::{self, Profile},
    remote::Remote,
    slot::Slot,
    source::{Namespace, Source},
    store::{Stamp, Store},
};

const ADDRESS: &str = "https://instar-luau.github.io/instar";

const REFRESH_AGE: Duration = Duration::from_hours(12);

const EXPIRY_AGE: Duration = Duration::from_hours(7 * 24);

type Texts = Vec<(PathBuf, Arc<str>)>;

#[derive(Eq, Hash, PartialEq)]
struct Scope {
    security: Option<Security>,
    definitions: Vec<PathBuf>,
    globals: Vec<String>,
}

/// What Luau, Roblox, and custom environments declare. Clones share everything loaded so far.
#[derive(Clone)]
pub struct Library(Arc<Shared>);

struct Shared {
    remote: Remote,
    store: Option<Store>,
    profiles: [Slot<Profile>; 4],
    symbols: [Slot<Symbols>; 4],
    documentation: [Slot<Catalog>; 2],
    catalogs: Derived<PathBuf, Arc<str>, Catalog>,
    names: Derived<Scope, Texts, Names>,
}

impl Default for Library {
    fn default() -> Self {
        let directory = dirs::cache_dir().map(|directory| directory.join("instar"));

        Self::new(ADDRESS, directory)
    }
}

impl Library {
    /// Uses files published at an address, and keeps them in a folder.
    #[must_use]
    pub fn new(address: &str, directory: Option<PathBuf>) -> Self {
        Self(Arc::new(Shared {
            remote: Remote::new(address),
            store: directory.map(Store::new),
            profiles: Default::default(),
            symbols: Default::default(),
            documentation: Default::default(),
            catalogs: Derived::default(),
            names: Derived::default(),
        }))
    }

    /// Downloads everything again, for the next start, and returns the replaced files.
    ///
    /// # Errors
    /// A download failed, or the cache is not writable.
    pub fn refresh(&self) -> Result<Vec<PathBuf>, Error> {
        let mut paths = Vec::new();

        for source in Source::ALL {
            let text = self.0.remote.fetch(source)?;

            if let Some(store) = &self.0.store {
                paths.push(store.write(source, &text)?);
            }
        }

        Ok(paths)
    }

    /// Returns the names that a file can use without declaring them.
    ///
    /// # Errors
    /// Settings, declarations, or Roblox types are unavailable.
    pub fn names(&self, project: &Project, path: &Path) -> Result<Arc<Names>, Error> {
        let settings = project.settings(path)?;
        let environment = &settings.environment;
        let security = project.is_roblox(path)?.then_some(environment.security);

        let definitions = environment
            .definitions
            .iter()
            .map(|path| Ok((path.clone(), project.contents(path)?)))
            .collect::<Result<Texts, Error>>()?;

        let scope = Scope {
            security,
            definitions: definitions.iter().map(|(path, _)| path.clone()).collect(),
            globals: environment.globals.clone(),
        };

        self.0.names.get(scope, definitions, |definitions| {
            let symbols = match security {
                Some(security) => self.0.symbols(security)?.as_ref().clone(),
                None => Symbols::default(),
            };

            Ok(names(symbols, definitions, &environment.globals))
        })
    }

    /// Finds the documentation of a symbol, such as `@luau/global/print`, for code in a file.
    ///
    /// # Errors
    /// Settings or documentation files are unavailable.
    pub fn documentation(
        &self,
        project: &Project,
        path: &Path,
        symbol: &str,
    ) -> Result<Option<Documentation>, Error> {
        let settings = project.settings(path)?;

        let custom = settings
            .environment
            .documentation
            .iter()
            .rev()
            .map(|path| {
                self.0
                    .catalogs
                    .get(path.clone(), project.contents(path)?, |text| {
                        Catalog::custom(path.display().to_string(), Arc::clone(text))
                    })
            })
            .collect::<Result<Vec<_>, Error>>()?;

        let find = |symbol: &str| {
            for catalog in &custom {
                if let Some(found) = catalog.get(&local(symbol))? {
                    return Ok(Some(found));
                }
            }

            let namespace = if symbol.starts_with("@luau/") {
                Namespace::Luau
            } else if symbol.starts_with("@roblox/") && project.is_roblox(path)? {
                Namespace::Roblox
            } else {
                return Ok::<_, Error>(None);
            };

            self.0.documentation(namespace)?.get(symbol)
        };

        let mut symbol = symbol.to_owned();
        let mut visited = HashSet::new();

        loop {
            let Some(found) = find(&symbol)? else {
                return Ok(None);
            };

            if !is_symbol(&found.text) {
                return Ok(Some(found));
            }

            if !visited.insert(symbol) {
                return Ok(None);
            }

            symbol = found.text;
        }
    }
}

impl Shared {
    fn profile(&self, security: Security) -> Result<Arc<Profile>, Error> {
        self.profiles[security as usize].get(|| {
            let source = Source::Profile(security);

            self.load(source, |text, stamp| {
                profile::parse(source.path(), &text, stamp)
            })
        })
    }

    fn symbols(&self, security: Security) -> Result<Arc<Symbols>, Error> {
        self.symbols[security as usize].get(|| {
            let kept = self
                .store
                .as_ref()
                .and_then(|store| store.symbols(security));

            if let Some((symbols, stamp)) = kept
                && self.is_usable(Source::Profile(security), stamp)
            {
                return Ok(symbols);
            }

            let profile = self.profile(security)?;
            let symbols = profile.symbols();

            if let Some(store) = &self.store
                && let Some(stamp) = profile.stamp()
                && let Err(error) = store.keep(security, &symbols, stamp)
            {
                tracing::debug!(%error, "Could not keep the names that Roblox declares.");
            }

            Ok(symbols)
        })
    }

    fn documentation(&self, namespace: Namespace) -> Result<Arc<Catalog>, Error> {
        self.documentation[namespace as usize].get(|| {
            let source = Source::Documentation(namespace);

            self.load(source, |text, _| Catalog::new(source.path(), text.into()))
        })
    }

    fn is_usable(&self, source: Source, stamp: Stamp) -> bool {
        let age = stamp.age();

        if (REFRESH_AGE..EXPIRY_AGE).contains(&age)
            && let Some(store) = &self.store
        {
            refresh(self.remote.clone(), store.clone(), source);
        }

        age < EXPIRY_AGE
    }

    fn load<Value>(
        &self,
        source: Source,
        parse: impl Fn(String, Option<Stamp>) -> Result<Value, Error>,
    ) -> Result<Value, Error> {
        let stored = self
            .store
            .as_ref()
            .and_then(|store| store.read(source).transpose())
            .map(|stored| stored.and_then(|(text, stamp)| Ok((parse(text, Some(stamp))?, stamp))));

        let expired = match stored {
            Some(Ok((value, stamp))) if self.is_usable(source, stamp) => return Ok(value),

            Some(Ok((value, _))) => Some(value),

            Some(Err(error)) => {
                tracing::debug!(%error, "Replacing a file in the cache.");

                None
            }

            None => None,
        };

        let text = match (self.remote.fetch(source), expired) {
            (Ok(text), _) => text,

            (Err(error), Some(value)) => {
                tracing::warn!(%error, name = source.path(), "Using an old file, since its replacement did not download.");

                return Ok(value);
            }

            (Err(error), None) => return Err(error),
        };

        if let Some(store) = &self.store
            && let Err(error) = store.write(source, &text)
        {
            tracing::warn!(%error, "Could not keep a downloaded file.");
        }

        parse(text, None)
    }
}

impl Classes for Library {
    fn is_service(&self, class: &str) -> bool {
        self.0
            .profile(Security::None)
            .is_ok_and(|profile| profile.is_service(class))
    }

    fn has_member(&self, class: &str, name: &str) -> bool {
        self.0
            .profile(Security::None)
            .is_ok_and(|profile| profile.has_member(class, name))
    }
}

impl Assets for Library {
    fn roblox(
        &self,
        security: Security,
    ) -> Result<Arc<Roblox>, Box<dyn error::Error + Send + Sync>> {
        Ok(Arc::clone(self.0.profile(security)?.roblox()))
    }

    fn declarations(&self, security: Security) -> Option<PathBuf> {
        let store = self.0.store.as_ref()?;
        let profile = self.0.profile(security).ok()?;

        profile.file(|text| match store.declare(security, text) {
            Ok(path) => Some(path),

            Err(error) => {
                tracing::warn!(%error, "Could not write the Roblox declarations.");

                None
            }
        })
    }
}

fn refresh(remote: Remote, store: Store, source: Source) {
    thread::spawn(move || {
        let result = remote
            .fetch(source)
            .and_then(|text| store.write(source, &text));

        if let Err(error) = result {
            tracing::debug!(%error, name = source.path(), "Could not refresh a file.");
        }
    });
}

/// Returns whether documentation only names another symbol that has the text.
#[must_use]
pub fn is_symbol(text: &str) -> bool {
    text.starts_with('@') && text.contains('/') && !text.contains(char::is_whitespace)
}
