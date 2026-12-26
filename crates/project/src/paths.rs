use std::{
    ffi::OsStr,
    fs, io,
    path::{Component, Path, PathBuf},
};

use super::Error;

pub(crate) fn failure(path: &Path) -> impl FnOnce(io::Error) -> Error {
    |source| Error::Filesystem {
        path: path.to_owned(),
        source,
    }
}

pub(crate) fn is_missing(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

pub(crate) fn join(base: &Path, path: &Path) -> PathBuf {
    let mut joined = PathBuf::new();

    for component in base.join(path).components() {
        match component {
            Component::CurDir => {}

            Component::ParentDir => {
                joined.pop();
            }

            component => joined.push(component),
        }
    }

    joined
}

pub(crate) fn canonical(path: &Path) -> Result<Option<PathBuf>, Error> {
    match fs::canonicalize(path) {
        Ok(path) => text(&path).map(|text| Some(PathBuf::from(text))),
        Err(error) if is_missing(&error) => Ok(None),
        Err(error) => Err(failure(path)(error)),
    }
}

/// Returns a path as text with `/` between its parts.
///
/// # Errors
/// The path is not valid UTF-8.
pub fn text(path: &Path) -> Result<String, Error> {
    let text = path.to_str().ok_or_else(|| Error::Path {
        path: path.to_owned(),
        reason: "Expected valid UTF-8.",
    })?;

    if !cfg!(windows) {
        return Ok(text.to_owned());
    }

    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return Ok(format!("//{}", share.replace('\\', "/")));
    }

    let mut text = text
        .strip_prefix(r"\\?\")
        .unwrap_or(text)
        .replace('\\', "/");

    if matches!(text.as_bytes(), [b'a'..=b'z', b':', ..]) {
        text[..1].make_ascii_uppercase();
    }

    Ok(text)
}

/// Returns whether a path names Luau source.
#[must_use]
pub fn is_source(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "luau" || extension == "lua")
}

pub(crate) fn is_definition(path: &Path) -> bool {
    is_source(path)
        && path
            .file_stem()
            .is_some_and(|stem| Path::new(stem).extension() == Some(OsStr::new("d")))
}

pub(crate) fn name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
}
