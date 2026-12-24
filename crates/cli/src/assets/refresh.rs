use std::time::Instant;

use eyre::Result;
use instar_assets::Library;

use crate::output::{Progress, Terminal, plural};

pub(crate) fn refresh(terminal: &Terminal) -> Result<()> {
    let started = Instant::now();
    let progress = Progress::new(terminal, "Refreshing", "assets", || (0, 0));
    let files = Library::default().refresh()?;
    drop(progress);

    for file in &files {
        terminal.detail("Refreshed", file.display());
    }

    let object = plural(files.len(), "cached asset", "cached assets");
    terminal.finished("Refreshed", object, started);

    Ok(())
}
