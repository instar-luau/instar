use std::{
    fs::{self, File, Metadata},
    io::{self, ErrorKind, Write as _},
    path::PathBuf,
    time::{Duration, SystemTime},
};

use instar_lint::Symbols;
use instar_project::Security;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use super::{
    Error,
    source::{Source, level},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Stamp {
    length: u64,
    modified: SystemTime,
}

impl Stamp {
    fn new(file: &Metadata) -> io::Result<Self> {
        Ok(Self {
            length: file.len(),
            modified: file.modified()?,
        })
    }

    pub(crate) fn age(&self) -> Duration {
        SystemTime::now()
            .duration_since(self.modified)
            .unwrap_or(Duration::MAX)
    }
}

#[derive(Deserialize, Serialize)]
struct Extract<'text, Names> {
    version: &'text str,
    stamp: Stamp,
    symbols: Names,
}

#[derive(Clone)]
pub(crate) struct Store(PathBuf);

impl Store {
    pub(crate) fn new(directory: PathBuf) -> Self {
        Self(directory)
    }

    pub(crate) fn read(&self, source: Source) -> Result<Option<(String, Stamp)>, Error> {
        let path = self.0.join(source.path());

        let read = || {
            let file = File::open(&path)?;
            let stamp = Stamp::new(&file.metadata()?)?;

            Ok::<_, io::Error>((io::read_to_string(file)?, stamp))
        };

        match read() {
            Ok(found) => Ok(Some(found)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(source) => Err(Error::Cache { path, source }),
        }
    }

    pub(crate) fn write(&self, source: Source, text: &str) -> Result<PathBuf, Error> {
        self.replace(source.path(), text)
    }

    pub(crate) fn declare(&self, security: Security, text: &str) -> Result<PathBuf, Error> {
        let name = format!("roblox/{}.d.luau", level(security));
        let path = self.0.join(&name);

        if fs::read(&path).is_ok_and(|current| current == text.as_bytes()) {
            return Ok(path);
        }

        self.replace(&name, text)
    }

    pub(crate) fn symbols(&self, security: Security) -> Option<(Symbols, Stamp)> {
        let profile = fs::metadata(self.0.join(Source::Profile(security).path())).ok()?;
        let text = fs::read_to_string(self.0.join(names(security))).ok()?;
        let extract: Extract<'_, Symbols> = serde_json::from_str(&text).ok()?;

        (extract.version == VERSION && Stamp::new(&profile).ok()? == extract.stamp)
            .then_some((extract.symbols, extract.stamp))
    }

    pub(crate) fn keep(
        &self,
        security: Security,
        symbols: &Symbols,
        stamp: Stamp,
    ) -> Result<(), Error> {
        let name = names(security);

        let extract = Extract {
            version: VERSION,
            stamp,
            symbols,
        };

        let text = serde_json::to_string(&extract).map_err(|source| Error::Malformed {
            name: name.clone(),
            source,
        })?;

        self.replace(&name, &text).map(|_| ())
    }

    fn replace(&self, name: &str, text: &str) -> Result<PathBuf, Error> {
        let path = self.0.join(name);
        let directory = path.parent().unwrap_or(&self.0);

        let write = || {
            fs::create_dir_all(directory)?;
            let mut file = NamedTempFile::new_in(directory)?;
            file.write_all(text.as_bytes())?;
            file.persist(&path)?;

            Ok(())
        };

        match write() {
            Ok(()) => Ok(path),
            Err(source) => Err(Error::Cache { path, source }),
        }
    }
}

fn names(security: Security) -> String {
    format!("roblox/names/{}.json", level(security))
}
