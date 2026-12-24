use std::path::Path;

use crate::ignores::NAMES;

pub(crate) const MAIN: &str = "instar.toml";

pub(crate) const LUAU: [&str; 2] = [".luaurc", ".config.luau"];

pub(crate) fn is_configuration(path: &Path) -> bool {
    is_ignore_file(path)
        || path
            .file_name()
            .is_some_and(|name| name == MAIN || LUAU.iter().any(|other| name == *other))
}

pub(crate) fn is_ignore_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| NAMES.iter().any(|other| name == *other))
}
