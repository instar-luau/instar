use std::{
    fs::{self, File, OpenOptions, Permissions},
    io::{self, Read as _, Write as _},
    path::Path,
};

use same_file::Handle;
use tempfile::NamedTempFile;

use super::{Error, Workspace};

impl Workspace {
    /// Atomically replace changed disk text, preserving permissions and invalidating the cache.
    ///
    /// # Errors
    /// Rejects overlays, noncanonical destinations, concurrent changes and locking or I/O
    /// failures.
    pub fn write(&self, module: &str, original: &str, proposed: &str) -> Result<(), Error> {
        let path = Path::new(module);

        if self.sources.borrow().contains_key(module) || self.module(path)? != module {
            return Err(Error::Path {
                path: path.to_owned(),
                reason: "Writing requires a canonical file path with no editor overlay.",
            });
        }

        if original == proposed {
            return Ok(());
        }

        replace(path, original, proposed).map_err(|source| Error::Filesystem {
            path: path.to_owned(),
            source,
        })?;

        self.invalidate(module);

        Ok(())
    }
}

/// Stage beside the original, preserve permissions and replace atomically.
///
/// # Errors
/// Rejects symlinks, read-only files and changes to contents, permissions or identity. Locking or
/// filesystem errors also abort the write.
pub fn replace(path: &Path, original: &str, proposed: &str) -> io::Result<()> {
    let (mut file, permissions) = locked(path)?;

    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Write destination has no parent directory."))?;

    let mut staged = NamedTempFile::new_in(parent)?;
    staged.write_all(proposed.as_bytes())?;
    staged.as_file().set_permissions(permissions.clone())?;
    staged.as_file().sync_all()?;

    validate(&mut file, path, original, &permissions)?;
    fs::rename(staged.path(), path)?;
    staged.disable_cleanup(true);

    Ok(())
}

fn locked(path: &Path) -> io::Result<(File, Permissions)> {
    let metadata = fs::symlink_metadata(path)?;

    if !metadata.is_file() || metadata.permissions().readonly() {
        return Err(io::Error::other(
            "Cannot replace a nonregular or read-only file.",
        ));
    }

    let file = OpenOptions::new().read(true).write(true).open(path)?;
    file.try_lock().map_err(io::Error::other)?;

    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Cannot replace a nonregular file."));
    }

    Ok((file, metadata.permissions()))
}

fn validate(
    file: &mut File,
    path: &Path,
    original: &str,
    permissions: &Permissions,
) -> io::Result<()> {
    let mut current = Vec::new();

    (&mut *file)
        .take(original.len() as u64 + 1)
        .read_to_end(&mut current)?;

    if current != original.as_bytes() {
        return Err(io::Error::other(
            "File contents changed before replacement.",
        ));
    }

    let current_metadata = fs::symlink_metadata(path)?;

    if !current_metadata.is_file() || current_metadata.permissions() != *permissions {
        return Err(io::Error::other(
            "Write destination changed before replacement.",
        ));
    }

    let current = Handle::from_file(file.try_clone()?)?;

    if current != Handle::from_path(path)? {
        return Err(io::Error::other(
            "Write destination changed before replacement.",
        ));
    }

    Ok(())
}
