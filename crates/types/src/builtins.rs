use super::{
    Error,
    bridge::native::{self, Builtin},
    flags::{Flags, hold},
};

/// Lists the values and types that Luau itself declares, with their members.
///
/// # Errors
/// A checker uses flags, which could change the list.
pub fn builtins() -> Result<Vec<Builtin>, Error> {
    let _flags = hold(&Flags::new())?;

    Ok(native::builtins()?)
}
