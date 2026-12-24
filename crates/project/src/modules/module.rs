use std::{ops::Range, path::PathBuf};

use crate::instances::Location;

/// File as one of the scripts that it provides the code of.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Module {
    /// File with the code.
    pub path: PathBuf,

    /// Script instance, or nothing outside Roblox.
    pub location: Option<Location>,
}

/// Call of `require`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Import {
    /// Byte range of the argument.
    pub range: Range<usize>,

    /// Imported module, unless the argument leads nowhere.
    pub module: Option<Module>,
}

/// Next part of a path in a `require` call.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Suggestion {
    /// Name of a file, folder, or instance.
    pub name: String,

    /// Module with that name, or nothing if it only contains modules.
    pub module: Option<Module>,
}
