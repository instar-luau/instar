use std::{collections::BTreeMap, ops::Range, path::PathBuf};

use gen_lsp_types::{
    PrepareRenameParams, PrepareRenamePlaceholder, PrepareRenameResult, RenameParams, WorkspaceEdit,
};

use instar_syntax::{Target, is_name, rename as change};
use instar_types::Aspect;

use super::{
    Error, Result, Snapshot,
    subject::{self, Reach, Subject},
    usage,
};

pub(crate) fn prepare(
    snapshot: &Snapshot,
    parameters: &PrepareRenameParams,
) -> Result<Option<PrepareRenameResult>> {
    let place = &parameters.text_document_position_params;
    let path = snapshot.path(&place.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let offset = snapshot.anchor(&file, place.position);

    let Some(subject) = subject::find(snapshot, &path, &file, offset)? else {
        return Ok(None);
    };

    if !is_editable(snapshot, &subject)? {
        return Ok(None);
    }

    Ok(Some(PrepareRenameResult::PrepareRenamePlaceholder(
        PrepareRenamePlaceholder {
            range: snapshot.range(&file, &subject.range),
            placeholder: subject.name,
        },
    )))
}

pub(crate) fn rename(
    snapshot: &Snapshot,
    parameters: &RenameParams,
) -> Result<Option<WorkspaceEdit>> {
    let place = &parameters.text_document_position_params;
    let path = snapshot.path(&place.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let offset = snapshot.anchor(&file, place.position);
    let name = parameters.new_name.as_str();
    let subject = subject::find(snapshot, &path, &file, offset)?;

    let Some(subject) = subject else {
        return Err(Error::Refused(
            "There is no name here to change.".to_owned(),
        ));
    };

    if !is_editable(snapshot, &subject)? {
        return Err(Error::Refused(format!(
            "`{}` is not declared in this project.",
            subject.name
        )));
    }

    if !is_name(name) {
        return Err(Error::Refused(format!("`{name}` is not a valid name.")));
    }

    let mut files: BTreeMap<PathBuf, Vec<Range<usize>>> = BTreeMap::new();

    for usage in usage::everywhere(snapshot, &path, &file, &subject)? {
        let range = usage.range();
        files.entry(usage.path).or_default().push(range);
    }

    let mut changes = BTreeMap::new();

    for (path, ranges) in files {
        let refuse = |reason: &str| {
            Error::Refused(format!(
                "Cannot rename `{}` in `{}`. {reason}",
                subject.name,
                path.strip_prefix(snapshot.project.root())
                    .unwrap_or(&path)
                    .display()
            ))
        };

        if subject.reach == Reach::Everything && subject.name != name {
            let offsets: Vec<_> = ranges.iter().map(|range| range.start).collect();
            let taken = snapshot.origins(&path, &offsets, Aspect::Member, Some(name))?;

            if taken.iter().any(Option::is_some) {
                return Err(refuse(&format!("`{name}` already exists there.")));
            }
        }

        let file = snapshot.project.file(&path)?;
        let edits = change(&file, &ranges, name).map_err(|error| refuse(&error.to_string()))?;
        changes.insert(path, edits);
    }

    snapshot.changes(changes).map(Some)
}

fn is_editable(snapshot: &Snapshot, subject: &Subject) -> Result<bool> {
    if matches!(subject.target, Some(Target::Global(_))) {
        return Ok(false);
    }

    let Some(declaration) = &subject.declaration else {
        return Ok(false);
    };

    if snapshot.is_library(&declaration.path) {
        return Ok(false);
    }

    let text = snapshot.project.text(&declaration.path)?;

    Ok(text.get(declaration.range.clone()) == Some(subject.name.as_str()))
}
