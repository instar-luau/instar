use std::{env, time::Instant};

use eyre::{Result, WrapErr as _};

use super::{generation::generate, refresh::refresh};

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

    let root = dunce::canonicalize(&root)
        .wrap_err_with(|| format!("Could not find `{}`.", root.display()))?;

    if let Some(output) = &options.output {
        let (files, changed) = generate(terminal, &root, &root.join(output), &options.targets)?;
        let object = plural(files, "file", "files");
        let changed = plural(changed, "changed", "changed");
        terminal.finished("Generated", format_args!("{object} ({changed})"), started);
    }

    Ok(())
}
