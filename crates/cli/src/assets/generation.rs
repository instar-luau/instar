use std::{
    collections::BTreeMap,
    fs,
    io::{self, ErrorKind},
    path::Path,
};

use clap::ValueEnum;
use eyre::{Result, WrapErr as _};
use instar_generator::Inputs;
use instar_project::schema;

use crate::{
    output::{Progress, Terminal},
    replacement::replace,
};

pub(crate) const SCHEMA: &str = "schema.json";

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum Target {
    Schema,

    Environments,
}

pub(crate) fn includes(targets: &[Target], target: Target) -> bool {
    targets.is_empty() || targets.contains(&target)
}

pub(crate) fn generate(
    terminal: &Terminal,
    root: &Path,
    output: &Path,
    targets: &[Target],
) -> Result<(usize, usize)> {
    let progress = Progress::new(terminal, "Generating", "files", || (0, 0));
    let mut files = BTreeMap::new();

    if includes(targets, Target::Schema) {
        let schema = serde_json::to_string_pretty(&schema())?;
        files.insert(SCHEMA.to_owned(), schema + "\n");
    }

    if includes(targets, Target::Environments) {
        files.extend(instar_generator::generate(&Inputs::download()?)?);
    }

    drop(progress);
    let mut changed = 0;

    for (name, text) in &files {
        let path = output.join(name);

        changed += usize::from(
            write(&path, text)
                .wrap_err_with(|| format!("Could not write `{}`.", path.display()))?,
        );

        terminal.file("Generated", root, &path);
    }

    Ok((files.len(), changed))
}

fn write(path: &Path, text: &str) -> io::Result<bool> {
    let previous = match fs::read_to_string(path) {
        Ok(previous) if previous == text => return Ok(false),
        Ok(previous) => Some(previous),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };

    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }

    replace(path, previous.as_deref(), text)?;

    Ok(true)
}
