use std::{path::PathBuf, sync::Arc};

use instar_lint::Symbols;
use instar_project::{Origin, Problem};
use instar_syntax::File;

/// Names that a file can use without declaring them.
pub struct Names {
    /// Globals and types.
    pub symbols: Symbols,

    /// Mistakes in custom declaration files, whose names may be incomplete.
    pub problems: Vec<Problem>,
}

pub(crate) fn names(
    mut symbols: Symbols,
    definitions: &[(PathBuf, Arc<str>)],
    globals: &[String],
) -> Names {
    let mut problems = Vec::new();

    for (path, text) in definitions {
        let file = File::new(Arc::clone(text));

        problems.extend(file.errors().map(|error| Problem {
            origin: Origin::Declarations,
            path: Some(path.clone()),
            range: error.range,
            message: error.message.into_owned(),
        }));

        symbols.declare(&file);
    }

    for name in globals {
        symbols.insert(name);
    }

    Names { symbols, problems }
}
