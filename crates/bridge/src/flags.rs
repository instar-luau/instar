use std::collections::BTreeMap;

use crate::{bridge, error::Error};

/// Validate flag names and types without changing process state.
///
/// # Errors
/// Unknown flag or incompatible value.
pub fn validate_flags(values: BTreeMap<String, Flag>) -> Result<(), Error> {
    if values.is_empty() {
        return Ok(());
    }

    bridge::bindings::validate_flags(&bridge::flags(values)).map_err(|error| Error::Native {
        reason: error.what().to_owned(),
    })
}

/// Luau setting keyed without the `FFlag` or `FInt` prefix.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Flag {
    /// Feature switch registered as `FFlag`.
    Boolean(bool),

    /// Signed 32-bit `FInt` setting.
    Integer(i32),
}
