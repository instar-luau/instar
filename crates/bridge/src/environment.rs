use std::{collections::BTreeMap, sync::Arc};

use crate::{
    bridge::bindings::{self, Builtin},
    error::Error,
};

/// Declarations and Roblox permissions shared by modules.
#[derive(Clone, Debug, Default)]
pub struct Environment {
    /// Luau declarations in load order.
    pub definitions: Vec<Definition>,

    /// Roblox enum families and item names.
    pub enumerations: Option<Arc<BTreeMap<String, Vec<String>>>>,

    /// Empty grants no construction or service access.
    pub classes: Option<Arc<[Class]>>,

    /// Deprecated members and suggested replacements.
    pub deprecations: Arc<[Deprecation]>,

    /// Names accepted by `BrickColor.new`.
    pub palette: Arc<[String]>,
}

/// Keys for locating declaration errors and documentation.
#[derive(Clone, Debug)]
pub struct Definition {
    /// Source key in diagnostics.
    pub name: String,

    /// Prefix for generated catalog keys.
    pub namespace: String,

    /// Complete Luau declaration text.
    pub source: Arc<str>,
}

/// Roblox operations permitted on one class.
#[derive(Clone, Debug)]
pub struct Class {
    /// External type in the declarations.
    pub name: String,

    /// Accessible through `GetService`.
    pub is_service: bool,

    /// Constructible with `Instance.new`.
    pub is_creatable: bool,

    /// Access rules independent of construction rights.
    pub properties: Vec<Property>,
}

/// Independent permissions for a class property.
#[derive(Clone, Debug)]
pub struct Property {
    /// Field on the owning class.
    pub name: String,

    /// Allow reading this field.
    pub can_read: bool,

    /// Allow assignment to this field.
    pub can_write: bool,
}

/// Member marked deprecated in completions.
#[derive(Clone, Debug)]
pub struct Deprecation {
    /// Declaring type.
    pub owner: String,

    /// Member on that type.
    pub name: String,

    /// Suggested alternative, if available.
    pub replacement: Option<String>,
}

/// List builtins without loading project declarations.
///
/// # Errors
/// Incompatible active flags or registry initialization failure.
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
