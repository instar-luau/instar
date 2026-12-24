use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

use gen_lsp_types::{DocumentLink, DocumentLinkParams, Uri};

use super::{Result, Snapshot, highlighting::texts};

pub(crate) fn links(
    snapshot: &Snapshot,
    parameters: &DocumentLinkParams,
) -> Result<Option<Vec<DocumentLink>>> {
    let path = snapshot.path(&parameters.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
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

    let link = |range: &Range<usize>, target| DocumentLink {
        range: snapshot.range(&file, range),
        target: Some(target),
        tooltip: None,
        data: None,
    };

    let mut links = Vec::new();

    for ((start, end), targets) in targets {
        if targets.len() == 1
            && let Some(target) = targets.first()
        {
            links.push(link(&(start..end), snapshot.uri(target)?));
        }
    }

    for text in texts(&file) {
        links.extend(
            addresses(&file.text()[text.clone()])
                .into_iter()
                .map(|(range, target)| {
                    link(&(text.start + range.start..text.start + range.end), target)
                }),
        );
    }

    Ok(Some(links))
}

fn addresses(text: &str) -> Vec<(Range<usize>, Uri)> {
    let mut addresses = Vec::new();
    let mut offset = 0;

    while let Some(start) = ["https://", "http://"]
        .into_iter()
        .filter_map(|scheme| text[offset..].find(scheme))
        .min()
    {
        let start = offset + start;

        let end = text[start..]
            .find(|character: char| {
                character.is_whitespace() || matches!(character, '\'' | '"' | '`' | '<' | '>')
            })
            .map_or(text.len(), |length| start + length);

        let address = trim(&text[start..end]);

        if let Ok(uri) = address.parse::<Uri>()
            && uri.has_host()
        {
            addresses.push((start..start + address.len(), uri));
        }

        offset = end;
    }

    addresses
}

fn trim(mut address: &str) -> &str {
    loop {
        address = address.trim_end_matches(['.', ',', ';', ':']);

        let Some(closing) = address.chars().last() else {
            return address;
        };

        let opening = match closing {
            ')' => '(',
            ']' => '[',
            '}' => '{',
            _ => return address,
        };

        if address.matches(closing).count() <= address.matches(opening).count() {
            return address;
        }

        address = &address[..address.len() - 1];
    }
}
