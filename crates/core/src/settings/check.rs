//! Type inference and source selection.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Patterns;

/// Overrides shared file selection for type checking.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Configuration {
    /// Replace shared inclusions. `[]` selects nothing.
    pub include: Option<Patterns>,

    /// Replace shared exclusions. `[]` clears them.
    pub exclude: Option<Patterns>,

    /// Fallback for files without mode directives.
    pub mode: Mode,
}

/// Treatment of unannotated code.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Check uses against inferred types.
    Strict,

    /// Allow unannotated values to default to `any`.
    #[default]
    NonStrict,

    /// Report syntax errors only.
    NoCheck,
}
