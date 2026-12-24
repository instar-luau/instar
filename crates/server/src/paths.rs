use gen_lsp_types::{CompletionItem, CompletionItemKind};

use super::{Result, completion::Place, literal::Literal};

pub(crate) fn complete(place: &Place<'_>, literal: &Literal) -> Result<Vec<CompletionItem>> {
    let project = &place.snapshot.project;
    let navigator = project.navigator();
    let text = place.file.text();
    let typed = &text[literal.range.start..place.offset];

    let Some(module) = project.modules(place.path)?.into_iter().next() else {
        return Ok(Vec::new());
    };

    let Some(separator) = typed.rfind('/') else {
        let starts = ["./", "../", "@self"].map(ToOwned::to_owned);

        let aliases = navigator
            .aliases(&module)?
            .into_iter()
            .map(|alias| format!("@{alias}"));

        return Ok(starts
            .into_iter()
            .chain(aliases)
            .map(|start| CompletionItem {
                kind: Some(CompletionItemKind::Folder),
                text_edit: Some(place.edit(&literal.range, literal.escape(&start))),
                sort_text: Some(start.clone()),
                label: start,
                ..CompletionItem::default()
            })
            .collect());
    };

    let directory = &typed[..=separator];
    let start = literal.range.start + separator + 1;

    let end = text[place.offset..literal.range.end]
        .find('/')
        .map_or(literal.range.end, |length| place.offset + length);

    let mut items: Vec<_> = navigator
        .suggestions(&module, directory)?
        .into_iter()
        .map(|found| CompletionItem {
            kind: Some(if found.module.is_some() {
                CompletionItemKind::Module
            } else {
                CompletionItemKind::Folder
            }),
            detail: found
                .module
                .map(|module| place.snapshot.relative(&module.path)),
            text_edit: Some(place.edit(&(start..end), literal.escape(&found.name))),
            sort_text: Some(found.name.clone()),
            label: found.name,
            ..CompletionItem::default()
        })
        .collect();

    if directory.split_terminator('/').all(|part| part == "..") {
        items.push(CompletionItem {
            label: "..".to_owned(),
            kind: Some(CompletionItemKind::Folder),
            text_edit: Some(place.edit(&(start..end), "..".to_owned())),
            sort_text: Some("~".to_owned()),
            ..CompletionItem::default()
        });
    }

    items.sort_by(|left, right| left.sort_text.cmp(&right.sort_text));

    Ok(items)
}
