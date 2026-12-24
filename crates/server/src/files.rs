use gen_lsp_types::{MessageType, RenameFilesParams, WorkspaceEdit};

use super::{Result, Snapshot};

const SHOWN_FILES: usize = 3;

pub(crate) fn rename(
    snapshot: &Snapshot,
    parameters: &RenameFilesParams,
) -> Result<Option<WorkspaceEdit>> {
    let moves: Vec<_> = parameters
        .files
        .iter()
        .map(|file| Ok((snapshot.path(&file.old_uri)?, snapshot.path(&file.new_uri)?)))
        .collect::<Result<_>>()?;

    let relocation = snapshot.project.relocate(&moves, &snapshot.library)?;

    if !relocation.failures.is_empty() {
        let names: Vec<_> = relocation
            .failures
            .iter()
            .take(SHOWN_FILES)
            .map(|path| {
                let path = path.strip_prefix(snapshot.project.root()).unwrap_or(path);

                format!("`{}`", path.display())
            })
            .collect();

        let rest = match relocation.failures.len() - names.len() {
            0 => String::new(),
            count => format!(" and {count} more"),
        };

        snapshot.client.show(
            MessageType::Warning,
            format!(
                "Some imports have to be updated by hand in {}{rest}.",
                names.join(", ")
            ),
        );
    }

    if relocation.edits.is_empty() {
        return Ok(None);
    }

    snapshot.changes(relocation.edits).map(Some)
}
