use std::{
    fs,
    io::{self, ErrorKind, Write as _},
    path::Path,
};

use tempfile::NamedTempFile;

use super::interrupt;

pub(crate) fn replace(path: &Path, before: Option<&str>, after: &str) -> io::Result<()> {
    let _delay = interrupt::delay();

    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("This path has no folder."))?;

    let mut file = NamedTempFile::new_in(directory)?;
    file.write_all(after.as_bytes())?;

    let Some(before) = before else {
        file.persist_noclobber(path)?;

        return Ok(());
    };

    let permissions = fs::metadata(path)?.permissions();

    if permissions.readonly() {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "The file is read-only.",
        ));
    }

    file.as_file().set_permissions(permissions)?;

    if fs::read(path)? != before.as_bytes() {
        return Err(io::Error::other("The file changed in the meantime."));
    }

    file.persist(path)?;

    Ok(())
}
