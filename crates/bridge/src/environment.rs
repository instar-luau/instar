use std::{collections::BTreeMap, sync::Arc};

use crate::{
    bridge::bindings::{self, Builtin},
    error::Error,
};

/// Ordered declarations, enum data, and class capabilities for one named environment.
#[derive(Clone, Debug, Default)]
pub struct Environment {
    /// Declaration files in application order.
    pub definitions: Vec<Definition>,

    /// Optional Roblox enum families and their item names.
    pub enumerations: Option<Arc<BTreeMap<String, Vec<String>>>>,

    /// Optional class permissions; an empty list grants no construction or service capabilities.
    pub classes: Option<Arc<[Class]>>,

    /// Deprecated type members and their optional suggested replacements.
    pub deprecations: Arc<[Deprecation]>,

    /// Roblox `BrickColor` names accepted by `BrickColor.new`.
    pub palette: Arc<[String]>,
}

/// A declaration source with its diagnostic identity and documentation namespace.
#[derive(Clone, Debug)]
pub struct Definition {
    /// Host-owned source identity used in diagnostics.
    pub name: String,

    /// Documentation symbol namespace.
    pub namespace: String,

    /// Complete declaration source text.
    pub source: Arc<str>,
}

/// Capabilities applied to a declared Roblox class.
#[derive(Clone, Debug)]
pub struct Class {
    /// Declared class name.
    pub name: String,

    /// Whether the class is available through `GetService`.
    pub is_service: bool,

    /// Whether the class is available through `Instance.new`.
    pub is_creatable: bool,

    /// Independent property permissions.
    pub properties: Vec<Property>,
}

/// Read and write permissions applied to a declared property.
#[derive(Clone, Debug)]
pub struct Property {
    /// Declared property name.
    pub name: String,

    /// Whether reads are permitted.
    pub can_read: bool,

    /// Whether writes are permitted.
    pub can_write: bool,
}

/// A deprecated member of a declared type.
#[derive(Clone, Debug)]
pub struct Deprecation {
    /// Declared type name.
    pub owner: String,

    /// Declared member name.
    pub name: String,

    /// Suggested replacement, when available.
    pub replacement: Option<String>,
}

/// Return registered builtin symbols using native registry defaults.
///
/// # Errors
/// Returns invalid native flag settings or registry initialization failures.
pub fn builtins() -> Result<Vec<Builtin>, Error> {
    let mut symbols = Vec::new();

    let is_available = bindings::builtins(
        &bindings::BuiltinFlags {
            settings: &[],
            scoped: &[],
        },
        &mut symbols,
    )
    .map_err(|error| Error::Native {
        reason: error.what().to_owned(),
    })?;

    if is_available {
        Ok(symbols)
    } else {
        Err(Error::FlagsBusy)
    }
}
