use std::collections::{BTreeMap, BTreeSet};

use gen_lsp_types::{DocumentLink, DocumentLinkParams};

use super::{Result, Snapshot};

pub(crate) fn links(
    snapshot: &Snapshot,
    parameters: &DocumentLinkParams,
) -> Result<Option<Vec<DocumentLink>>> {
    let (path, file) = snapshot.open(&parameters.text_document.uri)?;
    let mut targets: BTreeMap<(usize, usize), BTreeSet<_>> = BTreeMap::new();

    for module in snapshot.project.modules(&path)? {
        for import in snapshot.project.imports(&module, &snapshot.library)? {
            if let Some(module) = import.module {
                targets
                    .entry((import.range.start, import.range.end))
                    .or_default()
                    .insert(module.path);
            }
        }
    }

    let mut links = Vec::new();

    for ((start, end), targets) in targets {
        if targets.len() == 1
            && let Some(target) = targets.first()
        {
            links.push(DocumentLink {
                range: snapshot.range(&file, &(start..end)),
                target: Some(snapshot.uri(target)?),
                tooltip: None,
                data: None,
            });
        }
    }

    Ok(Some(links))
}
