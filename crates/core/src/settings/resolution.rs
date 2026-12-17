//! Module aliases and Roblox sourcemap discovery.

use std::{collections::BTreeMap, mem, path::PathBuf};

use figment::{
    Error,
    value::{Dict, Value},
};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::schema;

/// Resolve `require` paths to project files or instances.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Configuration {
    /// Replace discovery with explicit maps. `[]` disables discovery.
    #[schemars(extend("items" = schema::path()))]
    pub sourcemaps: Option<Vec<PathBuf>>,

    /// Case-insensitive names mapped to file-relative paths.
    #[schemars(extend("propertyNames" = schema::alias(), "additionalProperties" = schema::path()))]
    pub aliases: BTreeMap<String, PathBuf>,

    /// Replace automatic Rojo discovery with this command.
    pub generator: Option<Generator>,
}

/// Emit one JSON map per line on stdout, starting with the initial map.
#[derive(
    Clone, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Deserialize, JsonSchema, Serialize,
)]
#[serde(default, deny_unknown_fields)]
pub struct Generator {
    /// Empty disables generation.
    pub command: String,

    /// Arguments shared by batch and watch modes.
    #[serde(rename = "args")]
    pub arguments: Vec<String>,

    /// Working directory from the defining configuration.
    #[serde(skip)]
    pub directory: PathBuf,

    #[serde(skip)]
    pub(crate) project: Option<PathBuf>,
}

pub(super) fn normalize(values: &mut Dict) -> Result<(), Box<Error>> {
    let Some(Value::Dict(_, resolution)) = values.get_mut("resolve") else {
        return Ok(());
    };

    let Some(Value::Dict(_, aliases)) = resolution.get_mut("aliases") else {
        return Ok(());
    };

    for (name, value) in mem::take(aliases) {
        let canonical = name.to_ascii_lowercase();

        if aliases.insert(canonical, value).is_some() {
            return Err(Box::new(
                Error::from("Duplicate case-insensitive alias.")
                    .with_path("resolve")
                    .with_path("aliases")
                    .with_path(&name),
            ));
        }
    }

    Ok(())
}
