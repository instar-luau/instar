use std::{
    borrow::Cow,
    collections::BTreeMap,
    env, fmt,
    path::{Path, PathBuf},
};

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

use serde::{
    Deserialize, Deserializer,
    de::{Error, MapAccess, Visitor},
};

use crate::paths::join;

#[derive(Clone, Debug, Default)]
pub(crate) struct Aliases(BTreeMap<String, String>);

impl Aliases {
    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    pub(crate) fn apply(&self, directory: &Path, folders: &mut BTreeMap<String, PathBuf>) {
        let resolved: Vec<_> = self
            .names()
            .filter_map(|name| {
                let folder = self.folder(name, directory, folders, self.0.len())?;

                Some((name.to_owned(), join(directory, &folder)))
            })
            .collect();

        folders.extend(resolved);
    }

    fn folder(
        &self,
        name: &str,
        directory: &Path,
        inherited: &BTreeMap<String, PathBuf>,
        depth: usize,
    ) -> Option<PathBuf> {
        let Some(value) = self.get(name) else {
            return inherited.get(name).cloned();
        };

        if let Some(value) = value.strip_prefix('@') {
            let (name, rest) = value.split_once('/').unwrap_or((value, ""));
            let depth = depth.checked_sub(1)?;
            let folder = self.folder(&name.to_ascii_lowercase(), directory, inherited, depth)?;

            return Some(folder.join(rest));
        }

        if let Ok(rest) = Path::new(value).strip_prefix("~") {
            return Some(env::home_dir()?.join(rest));
        }

        Some(directory.join(value))
    }
}

impl<'de> Deserialize<'de> for Aliases {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        source.deserialize_map(Entries)
    }
}

struct Entries;

impl<'de> Visitor<'de> for Entries {
    type Value = Aliases;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a table of aliases")
    }

    fn visit_map<Access: MapAccess<'de>>(
        self,
        mut entries: Access,
    ) -> Result<Self::Value, Access::Error> {
        let mut aliases = BTreeMap::new();

        while let Some(Name(name)) = entries.next_key()? {
            if aliases.contains_key(&name) {
                return Err(Error::custom(format!("The alias `{name}` appears twice.")));
            }

            aliases.insert(name, entries.next_value()?);
        }

        Ok(Aliases(aliases))
    }
}

struct Name(String);

impl<'de> Deserialize<'de> for Name {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        let name = String::deserialize(source)?;

        let is_valid = !matches!(name.as_str(), "" | "." | "..")
            && !name.eq_ignore_ascii_case("self")
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));

        if is_valid {
            Ok(Self(name.to_ascii_lowercase()))
        } else {
            Err(Error::custom(format!("`{name}` cannot be an alias.")))
        }
    }
}

impl JsonSchema for Aliases {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Aliases".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "object",
            "propertyNames": {
                "type": "string",
                "pattern": "^[A-Za-z0-9._-]+$",
                "not": {
                    "anyOf": [
                        { "enum": [".", ".."] },
                        { "pattern": "^[sS][eE][lL][fF]$" }
                    ]
                }
            },
            "additionalProperties": { "type": "string" }
        })
    }
}
