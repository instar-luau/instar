use std::ops::Range;

use instar_syntax::{Edit, File};

use vermis::token::TokenKind;

const KEYWORDS: [(&str, &str); 2] = [("end", ""), ("until", " _")];

/// Closes the block whose first line ends just above an offset. The edit never touches the text
/// before the offset.
#[must_use]
pub fn close(file: &File, offset: usize) -> Option<Edit> {
    let text = file.text();
    let line = text.get(..offset)?.rfind('\n')? + 1;
    let header = text[..line].trim_end_matches(['\r', '\n']);

    let ending = if text[..line].ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    let opening = line - ending.len();

    if header.len() != opening || file.errors().next().is_none() || is_inside(file, opening) {
        return None;
    }

    let header = header.rfind('\n').map_or(0, |newline| newline + 1)..opening;
    let content = &text[header.clone()];
    let indentation = &content[..content.len() - content.trim_start().len()];

    let end = text[offset..]
        .find(['\r', '\n'])
        .map_or(text.len(), |length| offset + length);

    let rest = text[offset..end].trim_start();

    let next = text[end..].find('\n').map(|length| end + length + 1);

    let (range, before, after) = match next {
        _ if rest.starts_with([')', '}', ']']) => (offset..end, ending, rest),
        Some(next) => (next..next, "", ending),
        None => (end..end, ending, ""),
    };

    let brackets = brackets(file, &header);

    KEYWORDS
        .into_iter()
        .flat_map(|(keyword, condition)| {
            [(keyword, condition, ""), (keyword, condition, &brackets)]
        })
        .filter_map(|(keyword, condition, brackets)| {
            let start = format!("{before}{indentation}{keyword}");
            let closed = range.start + start.len() + condition.len();
            let candidate = format!("{start}{condition}{brackets}{after}");
            let remaining = remaining(file, &range, &candidate, &header, closed)?;

            Some((remaining, format!("{start}{brackets}{after}")))
        })
        .min_by_key(|(remaining, _)| *remaining)
        .map(|(_, replacement)| Edit { range, replacement })
}

fn is_inside(file: &File, offset: usize) -> bool {
    let tree = file.tree();

    tree.tokens.iter().chain(&tree.comments).any(|token| {
        let range = file.range(token.span());

        let is_open = matches!(
            token.kind,
            TokenKind::MalformedString | TokenKind::MalformedComment
        );

        range.start < offset && (offset < range.end || is_open && offset == range.end)
    })
}

fn brackets(file: &File, line: &Range<usize>) -> String {
    let mut open = Vec::new();

    for token in &file.tree().tokens {
        let range = file.range(token.span());

        if range.start < line.start || range.end > line.end {
            continue;
        }

        match &file.text()[range] {
            "(" => open.push(')'),
            "{" => open.push('}'),
            "[" => open.push(']'),
            ")" | "}" | "]" => drop(open.pop()),
            _ => {}
        }
    }

    open.into_iter().rev().collect()
}

fn remaining(
    file: &File,
    range: &Range<usize>,
    replacement: &str,
    opening: &Range<usize>,
    closed: usize,
) -> Option<usize> {
    let edited = File::new(Edit::apply(
        file.text(),
        vec![Edit {
            range: range.clone(),
            replacement: replacement.to_owned(),
        }],
    ));

    let inserted = range.start..range.start + replacement.len();
    let mut count = 0;

    for error in edited.errors() {
        let start = if error.range.start < inserted.start {
            error.range.start
        } else if error.range.start >= inserted.end {
            error.range.start - inserted.len() + range.len()
        } else {
            return None;
        };

        if !file
            .errors()
            .any(|other| other.range.start == start && other.message == error.message)
        {
            return None;
        }

        count += 1;
    }

    let is_closed = edited.tree().nodes().any(|node| {
        let node = edited.node(node);

        node.end == closed && opening.contains(&node.start)
    });

    (is_closed && count < file.errors().count()).then_some(count)
}
