use std::{collections::BTreeMap, sync::Arc};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Patterns, check, environment, format, imports, lint, resolution, schema};

/// Settings shared by the CLI and language server.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Configuration {
    /// Gitignore patterns relative to this file. `[]` selects nothing.
    pub include: Option<Patterns>,

    /// Paths to remove. `[]` clears inherited exclusions.
    pub exclude: Option<Patterns>,

    /// Omit `FFlag` and `FInt` prefixes. All modules must agree.
    #[schemars(extend("propertyNames" = schema::identifier()))]
    pub flags: BTreeMap<String, Flag>,

    /// File selection and fallback checking mode.
    pub check: check::Configuration,

    /// Files for workspace symbols and automatic imports.
    pub index: Selection,

    /// Limit which indexed exports appear in completions.
    #[serde(rename = "import")]
    pub imports: Arc<imports::Configuration>,

    /// Aliases and sourcemaps for `require`.
    pub resolve: resolution::Configuration,

    /// Globals, declarations and Roblox permissions.
    pub environment: environment::Configuration,

    /// File layout and import ordering.
    pub format: format::Configuration,

    /// File selection, rules and severities.
    pub lint: lint::Configuration,
}

/// Each omitted field inherits its shared counterpart.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Selection {
    /// Replace the shared set of eligible paths.
    pub include: Option<Patterns>,

    /// Replace the shared list of excluded paths.
    pub exclude: Option<Patterns>,
}

/// Must match Luau's registered flag type.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema, Serialize)]
#[serde(untagged)]
pub enum Flag {
    /// Feature switch for `FFlag`.
    Boolean(bool),

    /// Signed 32-bit value for `FInt`.
    Integer(#[schemars(range(min = i32::MIN, max = i32::MAX))] i32),
}
