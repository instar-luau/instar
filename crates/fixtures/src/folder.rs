use std::{io, path::PathBuf};

use tempfile::TempDir;

/// Creates a temporary folder, and returns it with its path as programs print it.
///
/// # Errors
/// The folder cannot be created.
pub fn folder() -> io::Result<(TempDir, PathBuf)> {
    let folder = TempDir::new()?;
    let path = dunce::canonicalize(folder.path())?;

    Ok((folder, path))
}
