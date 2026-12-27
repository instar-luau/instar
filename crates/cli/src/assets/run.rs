use std::time::Instant;

use eyre::{Result, WrapErr as _};

use super::{generation::generate, refresh::refresh};

use crate::{
    arguments::{Assets, folder},
    output::{Terminal, plural},
};

pub(crate) fn run(options: &Assets, terminal: &Terminal) -> Result<()> {
    if options.should_refresh {
        return refresh(terminal);
    }

    let started = Instant::now();

    let root = folder(options.root.as_deref())?;

    let root = dunce::canonicalize(&root)
        .wrap_err_with(|| format!("Could not find `{}`.", root.display()))?;

    if let Some(output) = &options.output {
        let (files, changed) = generate(terminal, &root, &root.join(output), &options.targets)?;
        let object = plural(files, "file", "files");

        terminal.finished(
            "Generated",
            format_args!("{object} ({changed} changed)"),
            started,
        );
    }

    Ok(())
}
