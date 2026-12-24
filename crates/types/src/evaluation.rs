use serde_json::Value;

use super::{bridge::native, flags::keep};

/// Runs a `.config.luau` file and returns the table that it returns.
///
/// # Errors
/// The code is malformed, fails, takes too long, or returns something else.
pub fn evaluate(_name: &str, text: &str) -> Result<Value, String> {
    let _flags = keep();

    let table = native::evaluate(text).map_err(|error| error.to_string())?;

    serde_json::from_str(&table).map_err(|error| error.to_string())
}
