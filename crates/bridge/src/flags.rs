use std::collections::BTreeMap;

use crate::{bridge, error::Error};

/// Check flag names and types without changing the process-wide flag values.
///
/// # Errors
/// Returns an error for an unknown flag or an incompatible value.
pub fn validate_flags(values: BTreeMap<String, Flag>) -> Result<(), Error> {
    if values.is_empty() {
        return Ok(());
    }

    bridge::bindings::validate_flags(&bridge::flags(values)).map_err(|error| Error::Native {
        reason: error.what().to_owned(),
    })
}

/// A registered native Luau flag override.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Flag {
    /// A boolean flag value.
    Boolean(bool),

    /// A signed 32-bit integer flag value.
    Integer(i32),
}
