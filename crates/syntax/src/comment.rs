use vermis::tree::Tag;

use super::{File, Symbol, ancestry, outline};

/// Returns the comments right above the declaration of a name, without their markers.
#[must_use]
pub fn comments(file: &File, offset: usize) -> Option<String> {
    let text = file.text();
    let tree = file.tree();

    if tree.comments.is_empty() {
        return None;
    }

    let line = |offset: usize| {
        text[..offset]
            .rfind('\n')
            .map_or(file.start(), |newline| newline + 1)
    };

    let start = declaration(&outline(file), offset).unwrap_or_else(|| assignment(file, offset));
    let mut end = line(start);

    if !text[end..start].trim().is_empty() {
        return None;
    }

    let mut parts = Vec::new();

    let preceding = tree
        .comments
        .partition_point(|comment| file.range(comment.span()).end <= end);

    for comment in tree.comments[..preceding].iter().rev() {
        let range = file.range(comment.span());
        let start = line(range.start);
        let gap = &text[range.end..end];

        let is_adjacent = gap.trim().is_empty() && gap.matches('\n').count() == 1;
        let is_alone = text[start..range.start].trim().is_empty();

        if !is_adjacent || !is_alone || text[range.clone()].starts_with("--!") {
            break;
        }

        parts.push(contents(&text[range]));
        end = start;
    }

    parts.reverse();

    let text = parts.join("\n");

    let indentation = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start_matches([' ', '\t']).len())
        .min()?;

    let lines: Vec<_> = text
        .lines()
        .map(|line| line.get(indentation..).unwrap_or_default().trim_end())
        .collect();

    let text = lines.join("\n").trim().to_owned();

    (!text.is_empty()).then_some(text)
}

fn declaration(symbols: &[Symbol], offset: usize) -> Option<usize> {
    let symbol = symbols
        .iter()
        .find(|symbol| symbol.range.start <= offset && offset <= symbol.range.end)?;

    if symbol.selection.contains(&offset) {
        Some(symbol.range.start)
    } else {
        declaration(&symbol.children, offset)
    }
}

fn assignment(file: &File, offset: usize) -> usize {
    let tree = file.tree();

    ancestry(file, offset)
        .into_iter()
        .rev()
        .find(|node| tree.node(*node).tag() == Tag::Assignment)
        .map(|node| file.node(node))
        .filter(|range| !file.text()[range.start..offset].contains('='))
        .map_or(offset, |range| range.start)
}

fn contents(comment: &str) -> &str {
    let block = comment.strip_prefix("--[").and_then(|text| {
        let (level, text) = text.split_once('[')?;

        level
            .bytes()
            .all(|byte| byte == b'=')
            .then(|| text.strip_suffix(&format!("]{level}]")))?
    });

    block.unwrap_or_else(|| {
        let text = comment
            .strip_prefix("---")
            .or_else(|| comment.strip_prefix("--"))
            .unwrap_or(comment);

        text.strip_prefix(' ').unwrap_or(text)
    })
}
