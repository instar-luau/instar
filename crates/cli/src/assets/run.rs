use std::{env, path::PathBuf, time::Instant};

use eyre::{Result, WrapErr as _};

use super::{
    association::Association,
    generation::{SCHEMA, generate, includes},
    refresh::refresh,
};

use crate::{
    arguments::Assets,
    output::{Terminal, plural},
};

pub(crate) fn run(options: &Assets, terminal: &Terminal) -> Result<()> {
    if options.should_refresh {
        return refresh(terminal);
    }

    let started = Instant::now();

    let root = match &options.root {
        Some(root) => root.clone(),
        None => env::current_dir().wrap_err("Could not find the current folder.")?,
    };

    let root = root
        .canonicalize()
        .wrap_err_with(|| format!("Could not find `{}`.", root.display()))?;

    let output: Option<PathBuf> = options.output.as_ref().map(|output| root.join(output));

    let schema = output
        .as_ref()
        .filter(|_| includes(&options.targets, super::Target::Schema))
        .map(|output| output.join(SCHEMA));

    let association = options
        .associate
        .map(|tool| Association::new(&root, tool, schema.as_deref()))
        .transpose()?;

    if let Some(output) = output {
        let (files, changed) = generate(terminal, &root, &output, &options.targets)?;
        let object = plural(files, "file", "files");
        let changed = plural(changed, "changed", "changed");
        terminal.finished("Generated", format_args!("{object} ({changed})"), started);
    }

    if let Some(association) = association {
        association.apply()?;
        terminal.file("Associated", &root, association.path());
        terminal.finished("Associated", "schema", started);
    }

    Ok(())
}
