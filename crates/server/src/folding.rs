use std::ops::Range;

use gen_lsp_types::{FoldingRange, FoldingRangeKind, FoldingRangeParams};
use instar_syntax::{File, Target, unwrap};
use serde_json::Value;

use vermis::{
    token::{Token, TokenKind},
    tree::{NodeIndex, NodeKind},
};

use super::{Client, Result, Snapshot};

pub(crate) fn folding(
    snapshot: &Snapshot,
    parameters: &FoldingRangeParams,
) -> Result<Option<Vec<FoldingRange>>> {
    let path = snapshot.path(&parameters.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let client = &snapshot.client;
    let folds_lines = client.supports("/textDocument/foldingRange/lineFoldingOnly");

    let limit = client
        .capability("/textDocument/foldingRange/rangeLimit")
        .and_then(Value::as_u64)
        .map_or(usize::MAX, |limit| limit as usize);

    let mut ranges: Vec<_> = folds(&file)
        .into_iter()
        .filter_map(|(range, kind)| {
            let range = snapshot.range(&file, &range);
            let is_line_end = range.end.character == 0;
            let end = range.end.line - u32::from(is_line_end);

            (range.start.line < end).then(|| FoldingRange {
                start_line: range.start.line,
                end_line: end,
                end_character: (!folds_lines && !is_line_end).then_some(range.end.character),
                kind: knows(client, &kind).then_some(kind),
                ..FoldingRange::default()
            })
        })
        .collect();

    ranges.dedup();
    ranges.truncate(limit);

    Ok(Some(ranges))
}

fn knows(client: &Client, kind: &FoldingRangeKind) -> bool {
    let pointer = "/textDocument/foldingRange/foldingRangeKind/valueSet";

    client.capability(pointer).is_none()
        || serde_json::to_value(kind)
            .ok()
            .and_then(|kind| Some(client.accepts(pointer, kind.as_str()?)))
            .unwrap_or(false)
}

fn folds(file: &File) -> Vec<(Range<usize>, FoldingRangeKind)> {
    let tree = file.tree();
    let mut folds = Vec::new();

    for node in tree.nodes() {
        if let Some(range) = block(file, node) {
            folds.push((range, FoldingRangeKind::Region));
        }

        if let NodeKind::Block { statements } = tree.node(node).kind() {
            let statements = tree.list(statements).iter().map(|entry| entry.node);

            folds.extend(
                imports(file, statements)
                    .into_iter()
                    .map(|range| (range, FoldingRangeKind::Imports)),
            );
        }
    }

    comments(file, &mut folds);
    folds.sort_by_key(|(range, _)| (range.start, range.end));
    folds.dedup_by(|(left, _), (right, _)| left == right);

    folds
}

fn block(file: &File, node: NodeIndex) -> Option<Range<usize>> {
    let tree = file.tree();

    let closing = match tree.node(node).kind() {
        NodeKind::Function { end, .. }
        | NodeKind::If { end, .. }
        | NodeKind::While { end, .. }
        | NodeKind::GenericFor { end, .. }
        | NodeKind::Do { end, .. }
        | NodeKind::Class { end, .. } => end,

        NodeKind::NumericFor { end_keyword, .. } => end_keyword,
        NodeKind::Repeat { until, .. } => until,

        NodeKind::Table { closing, .. }
        | NodeKind::TypeTable { closing, .. }
        | NodeKind::Arguments { closing, .. }
        | NodeKind::Parameters { closing, .. }
        | NodeKind::TypePack { closing, .. } => closing,

        NodeKind::Branch { .. } | NodeKind::Else { .. } => None,
        _ => return None,
    };

    let Range { start, end } = file.node(node);

    let end = closing.map_or(end, |closing| {
        let closing = file.range(tree.token(closing).span()).start;

        file.text()[..closing]
            .rfind('\n')
            .map_or(0, |newline| newline + 1)
    });

    (start < end && file.text()[start..end].contains('\n')).then_some(start..end)
}

fn imports(file: &File, statements: impl Iterator<Item = NodeIndex>) -> Vec<Range<usize>> {
    let mut groups: Vec<(Range<usize>, usize)> = Vec::new();

    for statement in statements.filter(|statement| is_import(file, *statement)) {
        let range = file.node(statement);

        match groups.last_mut() {
            Some((group, count)) if file.text()[group.end..range.start].trim().is_empty() => {
                group.end = range.end;
                *count += 1;
            }

            _ => groups.push((range, 1)),
        }
    }

    groups
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(range, _)| range)
        .collect()
}

fn is_import(file: &File, statement: NodeIndex) -> bool {
    let tree = file.tree();

    let (NodeKind::Local { values, .. } | NodeKind::Constant { values, .. }) =
        tree.node(statement).kind()
    else {
        return false;
    };

    tree.list(values).iter().any(|value| {
        let mut value = unwrap(tree, value.node);

        while let NodeKind::Field { receiver, .. } = tree.node(value).kind() {
            value = unwrap(tree, receiver);
        }

        matches!(
            tree.node(value).kind(),
            NodeKind::Call { callee, .. }
                if tree.text(callee) == b"require"
                    && matches!(file.names().target(callee), Some(Target::Global(_)))
        )
    })
}

fn comments(file: &File, folds: &mut Vec<(Range<usize>, FoldingRangeKind)>) {
    let tree = file.tree();
    let text = file.text();
    let is_unfinished = |token: &&Token| token.kind == TokenKind::MalformedComment;
    let mut regions = Vec::new();
    let mut groups: Vec<Range<usize>> = Vec::new();
    let mut is_open = false;

    for token in tree
        .comments
        .iter()
        .chain(tree.tokens.iter().filter(is_unfinished))
    {
        let range = file.range(token.span());
        let comment = &text[range.clone()];

        if token.kind != TokenKind::Comment || comment.starts_with("--!") {
            is_open = false;

            if token.kind != TokenKind::Comment {
                groups.push(range);
            }

            continue;
        }

        let marker = comment.trim_start_matches('-').trim_start();

        if marker.starts_with("#region") {
            regions.push(range.start);
        } else if marker.starts_with("#endregion")
            && let Some(start) = regions.pop()
        {
            folds.push((start..range.end, FoldingRangeKind::Region));
        }

        match groups.last_mut() {
            Some(group) if is_open && is_next(&text[group.end..range.start]) => {
                group.end = range.end;
            }

            _ => groups.push(range),
        }

        is_open = true;
    }

    folds.extend(
        groups
            .into_iter()
            .filter(|group| text[group.clone()].contains('\n'))
            .map(|group| (group, FoldingRangeKind::Comment)),
    );
}

fn is_next(gap: &str) -> bool {
    gap.trim().is_empty() && gap.matches('\n').count() == 1
}
