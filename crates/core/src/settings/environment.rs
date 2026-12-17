//! Globals and Roblox API permissions.

use std::path::PathBuf;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::schema;

/// Declarations and permissions visible to project modules.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Configuration {
    /// Omit to infer Roblox support from sourcemaps and generators.
    #[serde(rename = "roblox")]
    pub is_roblox: Option<bool>,

    /// Restrict available Roblox APIs by script permissions.
    pub security: Security,

    /// Extra global names, replacing the inherited list.
    #[schemars(extend("items" = schema::identifier()))]
    pub globals: Vec<String>,

    /// JSON file replacing Roblox class permissions.
    #[schemars(extend("anyOf" = [schema::path(), { "type": "null" }]))]
    pub capabilities: Option<PathBuf>,

    /// Custom declarations and documentation in load order.
    #[schemars(extend("uniqueItems" = true))]
    pub groups: Vec<Group>,
}

/// Files sharing a documentation prefix.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    /// Symbol prefix, such as `@project`.
    #[schemars(regex(pattern = "^@[A-Za-z0-9_-]+$"))]
    pub namespace: String,

    /// Luau declarations in load order.
    #[serde(default)]
    #[schemars(extend("items" = schema::path()))]
    pub definitions: Vec<PathBuf>,

    /// JSON symbol catalogs. Later files override duplicate keys.
    #[serde(default)]
    #[schemars(extend("items" = schema::path()))]
    pub documentation: Vec<PathBuf>,
}

/// Roblox API access by execution context.
#[derive(
    Copy, Clone, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Deserialize, JsonSchema, Serialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Security {
    /// Standard script permissions.
    #[default]
    None,

    /// Local script permissions.
    Local,

    /// Studio plugin permissions.
    Plugin,

    /// Includes Roblox-internal APIs.
    Roblox,
}
