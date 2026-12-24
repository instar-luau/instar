use std::{env, error::Error, fs, io::ErrorKind, path::Path};

/// Compares an output with the file that records it.
///
/// Setting the `UPDATE` environment variable writes the file instead.
///
/// # Errors
/// The output differs, or the file is inaccessible.
pub fn expect(path: &Path, actual: &str) -> Result<(), Box<dyn Error>> {
    if env::var_os("UPDATE").is_some() {
        return Ok(fs::write(path, actual)?);
    }

    let expected = match fs::read_to_string(path) {
        Ok(expected) => expected,

        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(format!("{} is missing; run with UPDATE=1", path.display()).into());
        }

        Err(error) => return Err(error.into()),
    };

    if expected == actual {
        return Ok(());
    }

    let line = expected
        .lines()
        .zip(actual.lines())
        .take_while(|(expected, actual)| expected == actual)
        .count();

    Err(format!(
        "{}:{} differs\nexpected: {}\n  actual: {}\n\n{actual}",
        path.display(),
        line + 1,
        expected.lines().nth(line).unwrap_or("(end)"),
        actual.lines().nth(line).unwrap_or("(end)"),
    )
    .into())
}
