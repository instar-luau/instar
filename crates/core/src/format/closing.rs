use std::ops::Range;

use vermis::{
    token::TokenKind,
    tree::{Diagnostic, Tree},
};

use crate::{edit::Edit, syntax};

const KEYWORDS: [(&str, &str); 2] = [("end", "end"), ("until", "until _")];

/// Close a block opened on the line before `offset`, the cursor after a typed newline.
///
/// The edit starts at or after the cursor and is kept only when it closes a block that starts on
/// the opening line and removes diagnostics without adding any.
#[must_use]
pub fn close(source: &str, offset: usize) -> Option<Edit> {
    let line = source.get(..offset)?.rfind('\n')? + 1;
    let typed = line - usize::from(source[..line - 1].ends_with('\r')) - 1;
    let newline = &source[typed..line];
    let opening = source[..typed].rfind('\n').map_or(0, |index| index + 1);
    let header = &source[opening..typed];
    let indentation = &header[..header.len() - header.trim_start().len()];

    let prefix = syntax::prefix(source);
    let tree = vermis::parse(&source.as_bytes()[prefix..]);

    if tree.diagnostics.is_empty() || is_quoted(&tree, typed - prefix.min(typed)) {
        return None;
    }

    let end = source[offset..]
        .find(['\r', '\n'])
        .map_or(source.len(), |index| offset + index);

    let rest = source[offset..end].trim_start();
    let is_closing = rest.starts_with([')', '}', ']']);

    let next = source[end..].find('\n').map(|index| end + index + 1);

    let (range, leading, trailing) = match next {
        _ if is_closing => (offset..end, newline, rest),
        Some(next) => (next..next, "", newline),
        None => (end..end, newline, ""),
    };

    let suffix = closers(&tree, prefix, opening..typed);
    let mut best: Option<(usize, String)> = None;

    for (keyword, checked) in KEYWORDS {
        for brackets in ["", suffix.as_str()] {
            let candidate = format!("{leading}{indentation}{checked}{brackets}{trailing}");
            let closed = range.start + leading.len() + indentation.len() + checked.len();

            if let Some(remaining) = remaining(
                source,
                &tree,
                prefix,
                &range,
                &candidate,
                &(opening..typed),
                closed,
            ) && best.as_ref().is_none_or(|(fewest, _)| remaining < *fewest)
            {
                best = Some((
                    remaining,
                    format!("{leading}{indentation}{keyword}{brackets}{trailing}"),
                ));
            }

            if suffix.is_empty() {
                break;
            }
        }
    }

    best.map(|(_, replacement)| Edit {
        expected: source[range.clone()].to_owned(),
        range,
        replacement,
    })
}

fn is_quoted(tree: &Tree<'_>, position: usize) -> bool {
    tree.tokens.iter().any(|token| match token.kind {
        TokenKind::MalformedString | TokenKind::MalformedComment => {
            token.span.start < position && position <= token.span.end
        }

        TokenKind::BlockComment
        | TokenKind::RawString
        | TokenKind::InterpolatedStringStart
        | TokenKind::InterpolatedStringMiddle
        | TokenKind::InterpolatedStringEnd
        | TokenKind::InterpolatedStringSimple => {
            token.span.start < position && position < token.span.end
        }

        _ => false,
    })
}

fn closers(tree: &Tree<'_>, prefix: usize, line: Range<usize>) -> String {
    let mut open = Vec::new();

    for token in &tree.tokens {
        if token.span.start + prefix < line.start || token.span.end + prefix > line.end {
            continue;
        }

        match token.bytes(tree.source) {
            b"(" => open.push(b')'),
            b"{" => open.push(b'}'),
            b"[" => open.push(b']'),

            closing @ (b")" | b"}" | b"]")
                if open.last().is_some_and(|expected| closing == [*expected]) =>
            {
                open.pop();
            }

            _ => {}
        }
    }

    open.into_iter().rev().map(char::from).collect()
}

fn remaining(
    source: &str,
    original: &Tree<'_>,
    prefix: usize,
    range: &Range<usize>,
    replacement: &str,
    opening: &Range<usize>,
    closed: usize,
) -> Option<usize> {
    let mut candidate = source.to_owned();
    candidate.replace_range(range.clone(), replacement);
    let tree = vermis::parse(&candidate.as_bytes()[prefix..]);

    if tree.diagnostics.len() >= original.diagnostics.len() {
        return None;
    }

    let inserted = range.start..range.start + replacement.len();

    let is_existing = |diagnostic: &Diagnostic| {
        let start = diagnostic.span.start + prefix;

        let mapped = if start < inserted.start {
            start
        } else if start >= inserted.end {
            start - inserted.len() + range.len()
        } else {
            return false;
        };

        original.diagnostics.iter().any(|existing| {
            existing.span.start + prefix == mapped && existing.message == diagnostic.message
        })
    };

    (tree.diagnostics.iter().all(is_existing)
        && tree.nodes.iter().any(|node| {
            node.span.end + prefix == closed && opening.contains(&(node.span.start + prefix))
        }))
    .then_some(tree.diagnostics.len())
}
