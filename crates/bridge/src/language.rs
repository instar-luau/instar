use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    slice,
};

use crate::{Error, Mode, bridge::bindings};

/// Inherited native Luau settings parsed independently of a frontend.
#[derive(Clone, Debug)]
pub struct Language {
    native: bindings::Language,
}

impl Language {
    /// Parse a configuration file over its parent's native settings.
    ///
    /// # Errors
    /// Returns malformed configuration or execution failures.
    pub fn parse(
        previous: Option<&Self>,
        name: &str,
        source: &str,
        is_executable: bool,
    ) -> Result<Self, Error> {
        let previous = previous.map_or(&[][..], |previous| slice::from_ref(&previous.native));

        let mut native =
            bindings::configure(previous, name, source, is_executable).map_err(|error| {
                Error::Native {
                    reason: error.what().to_owned(),
                }
            })?;

        for index in 0..native.aliases.len() {
            if native.aliases[index].configuration == name
                && let Some(target) = chain(&native.aliases, index, &mut Vec::new())
            {
                native.aliases[index].value = target.to_string_lossy().into_owned();
            }
        }

        Ok(Self { native })
    }

    /// Return the inherited language mode.
    #[must_use]
    pub fn mode(&self) -> Mode {
        match self.native.mode {
            bindings::Mode::Strict => Mode::Strict,
            bindings::Mode::NoCheck => Mode::NoCheck,
            _ => Mode::NonStrict,
        }
    }

    /// Return globals accepted by this configuration scope.
    #[must_use]
    pub fn globals(&self) -> &[String] {
        &self.native.globals
    }

    /// Resolve relative aliases against their defining configuration files.
    #[must_use]
    pub fn aliases(&self) -> BTreeMap<String, PathBuf> {
        self.native
            .aliases
            .iter()
            .map(|alias| (alias.name.clone(), target(alias)))
            .collect()
    }

    /// Whether this scope reports type errors alongside syntax errors.
    #[must_use]
    pub fn should_report_type_errors(&self) -> bool {
        self.native.should_report_type_errors
    }
}

fn target(alias: &bindings::Alias) -> PathBuf {
    let configuration = Path::new(&alias.configuration);
    let directory = configuration.parent().unwrap_or(configuration);
    let target = Path::new(&alias.value);

    if target.starts_with("~") {
        target.to_owned()
    } else {
        directory.join(target)
    }
}

fn chain(aliases: &[bindings::Alias], index: usize, visited: &mut Vec<usize>) -> Option<PathBuf> {
    let alias = &aliases[index];
    let path = alias.value.strip_prefix('@')?;
    let (name, rest) = path.split_once('/').unwrap_or((path, ""));
    let name = name.to_lowercase();

    if visited.contains(&index) {
        return None;
    }

    visited.push(index);

    let next = aliases.iter().position(|alias| alias.name == name)?;

    let base = if aliases[next].value.starts_with('@') {
        chain(aliases, next, visited)?
    } else {
        target(&aliases[next])
    };

    Some(if rest.is_empty() {
        base
    } else {
        base.join(rest)
    })
}
