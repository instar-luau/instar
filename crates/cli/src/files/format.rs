use std::{path::Path, sync::Arc};

use eyre::Result;
use instar_project::Project;

use super::Change;
use crate::finding::Finding;

pub(crate) fn format(project: &Project, path: &Path) -> Result<(Vec<Finding>, Option<Change>)> {
    let settings = project.settings(path)?;
    let file = project.file(path)?;
    let mistakes = Finding::syntax(&file, path);

    if !mistakes.is_empty() {
        return Ok((mistakes, None));
    }

    Ok(match instar_format::format(&file, &settings.format) {
        Ok(after) => {
            let change = Change {
                path: path.to_owned(),
                before: Arc::clone(file.text()),
                after,
            };

            (Vec::new(), Some(change))
        }

        Err(error) => (vec![Finding::mistake(&file, path, "format", error)], None),
    })
}
