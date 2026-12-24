use std::{path::Path, sync::Arc};

use eyre::Result;
use instar_project::Project;

use super::Change;
use crate::finding::Finding;

pub(crate) fn format(
    project: &Project,
    path: &Path,
) -> Result<std::result::Result<Change, Vec<Finding>>> {
    let settings = project.settings(path)?;
    let file = project.file(path)?;
    let mistakes = Finding::syntax(&file, path);

    if !mistakes.is_empty() {
        return Ok(Err(mistakes));
    }

    Ok(instar_format::format(&file, &settings.format)
        .map(|after| Change {
            path: path.to_owned(),
            before: Arc::clone(file.text()),
            after,
        })
        .map_err(|error| vec![Finding::mistake(&file, path, "format", error)]))
}
