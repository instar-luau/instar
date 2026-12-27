use gen_lsp_types::{
    DocumentFormattingParams, DocumentOnTypeFormattingParams, DocumentRangeFormattingParams,
    TextEdit,
};

use instar_project::Purpose;
use instar_syntax::{Edit, Error as Mistake};

use super::{Error, Result, Snapshot};

fn refuse(error: &Mistake) -> Error {
    Error::Refused(format!("Could not format this file. {}", error.message))
}

pub(crate) fn file(
    snapshot: &Snapshot,
    parameters: &DocumentFormattingParams,
) -> Result<Option<Vec<TextEdit>>> {
    let (path, file) = snapshot.open(&parameters.text_document.uri)?;

    if !snapshot.project.is_selected(&path, Purpose::Format)? {
        return Ok(None);
    }

    let settings = snapshot.project.settings(&path)?;

    let formatted =
        instar_format::format(&file, &settings.format).map_err(|error| refuse(&error))?;

    let edit = Edit::between(file.text(), &formatted);

    Ok(Some(snapshot.edits(&file, edit)))
}

pub(crate) fn range(
    snapshot: &Snapshot,
    parameters: &DocumentRangeFormattingParams,
) -> Result<Option<Vec<TextEdit>>> {
    let (path, file) = snapshot.open(&parameters.text_document.uri)?;

    if !snapshot.project.is_selected(&path, Purpose::Format)? {
        return Ok(None);
    }

    let settings = snapshot.project.settings(&path)?;
    let range = snapshot.bytes(&file, parameters.range);

    let edit = instar_format::format_range(&file, &settings.format, &range)
        .map_err(|error| refuse(&error))?;

    Ok(Some(snapshot.edits(&file, edit)))
}

pub(crate) fn close(
    snapshot: &Snapshot,
    parameters: &DocumentOnTypeFormattingParams,
) -> Result<Option<Vec<TextEdit>>> {
    let (_, file) = snapshot.open(&parameters.text_document.uri)?;
    let offset = snapshot.offset(&file, parameters.position);

    Ok(instar_format::close(&file, offset).map(|edit| snapshot.edits(&file, [edit])))
}
