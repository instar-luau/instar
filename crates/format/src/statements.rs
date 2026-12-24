use std::ops::Range;

use instar_syntax::File;

use vermis::tree::ListEntry;

use super::imports::{header, trailing};

pub(crate) fn lines(file: &File, entries: &[ListEntry]) -> Vec<Option<Range<usize>>> {
    let tree = file.tree();
    let text = &file.text()[file.start()..];
    let mut result = Vec::with_capacity(entries.len());

    let Some(first) = entries.first() else {
        return result;
    };

    let mut end = match tree.node(first.node).tokens().start.get() {
        0 => header(file)
            .checked_sub(1)
            .map_or(0, |last| tree.comments[last].span().end),

        token => tree.tokens[token - 1].span().end,
    };

    for entry in entries {
        let comment = trailing(tree, *entry);

        let leading = tree
            .comments
            .partition_point(|comment| comment.span().start < end);

        let start = tree
            .node(entry.node)
            .span()
            .start
            .min(leading_start(file, leading, end));

        let token = entry.separator.map_or_else(
            || tree.node(entry.node).span().end,
            |separator| tree.token(separator).span().end,
        );

        end = comment
            .checked_sub(1)
            .map_or(token, |last| tree.comments[last].span().end.max(token));

        let line = text[..start].rfind('\n').map_or(0, |newline| newline + 1);

        let next = text[end..]
            .find('\n')
            .map_or(text.len(), |newline| end + newline + 1);

        let is_isolated = text[line..start].trim().is_empty() && text[end..next].trim().is_empty();

        result.push(is_isolated.then(|| file.start() + line..file.start() + next));
    }

    result
}

fn leading_start(file: &File, comment: usize, end: usize) -> usize {
    let tree = file.tree();
    let mut end = end;

    for comment in &tree.comments[comment..] {
        let span = comment.span();

        if end == 0 || tree.source[end..span.start].contains(&b'\n') {
            return span.start;
        }

        end = span.end;
    }

    usize::MAX
}
