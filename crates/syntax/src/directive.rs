use std::{mem, ops::Range};

use vermis::{
    token::{Token, TokenKind},
    tree::{ListEntry, NodeIndex, NodeKind, Tree},
};

use super::{Error, File};

/// Part of Instar that a comment directs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tool {
    /// `-- format:`, `-- stylua:` and `-- instar-format` comments.
    Format,

    /// `-- instar-lint` comments.
    Lint,
}

/// Code that a comment exempts from a tool.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Region {
    /// Byte range in the whole text.
    pub range: Range<usize>,

    /// Byte range of the comment that starts the region.
    pub comment: Range<usize>,

    /// Byte ranges of the listed rules. An empty list stands for every rule.
    pub rules: Vec<Range<usize>>,
}

enum Command {
    Ignore,
    IgnoreAll,

    Off(bool),

    On,
}

struct Open {
    region: Region,
    list: NodeIndex,
    can_remain: bool,
}

/// Finds the code that comments exempt from a tool.
///
/// # Errors
/// A comment has an unknown command, covers nothing, or does not pair with another one.
pub fn regions(file: &File, tool: Tool) -> Result<Vec<Region>, Error> {
    let tree = file.tree();
    let mut regions = Vec::new();
    let mut open: Vec<Open> = Vec::new();

    for comment in &tree.comments {
        let range = file.range(comment.span());

        let Some((command, rest)) = directive(&file.text()[range.clone()], *comment, tool) else {
            continue;
        };

        let error = |message: &'static str| Error {
            range: range.clone(),
            message: message.into(),
        };

        let command = command.ok_or_else(|| error("Expected `ignore`, `off`, or `on`."))?;
        let offset = comment.span().start;

        let region = |covered| Region {
            range: covered,
            comment: range.clone(),
            rules: rules(rest, range.end),
        };

        match command {
            Command::IgnoreAll => regions.push(region(0..file.text().len())),

            Command::Ignore => {
                let (_, entries) = enclosing(tree, offset);
                let position = position(tree, entries, offset);

                let entry = entries
                    .get(position)
                    .ok_or_else(|| error("There is nothing after this comment to ignore."))?;

                regions.push(region(file.node(entry.node)));
            }

            Command::Off(can_remain) => {
                let (list, entries) = enclosing(tree, offset);

                if is_inside(tree, entries, offset) {
                    return Err(error("Place this comment between statements or fields."));
                }

                open.push(Open {
                    region: region(range.end..file.text().len()),
                    list,
                    can_remain,
                });
            }

            Command::On => {
                let (list, entries) = enclosing(tree, offset);

                if open.is_empty() {
                    return Err(error("There is no `off` comment before this one."));
                }

                if is_inside(tree, entries, offset) || open.iter().any(|open| open.list != list) {
                    return Err(error("Place this comment in the same block as `off`."));
                }

                for mut open in mem::take(&mut open) {
                    open.region.range.end = range.start;
                    regions.push(open.region);
                }
            }
        }
    }

    for open in open {
        if !open.can_remain {
            return Err(Error {
                range: open.region.comment,
                message: "There is no `on` comment after this one.".into(),
            });
        }

        regions.push(open.region);
    }

    regions.sort_by_key(|region| region.range.start);

    Ok(regions)
}

fn directive(text: &str, comment: Token, tool: Tool) -> Option<(Option<Command>, &str)> {
    if comment.kind != TokenKind::Comment {
        return None;
    }

    let body = text[2..].trim();

    let (command, is_stylua) = match tool {
        Tool::Lint => (body.strip_prefix("instar-lint")?, false),

        Tool::Format => body
            .strip_prefix("instar-format")
            .or_else(|| body.strip_prefix("format:"))
            .map(|command| (command, false))
            .or_else(|| Some((body.strip_prefix("stylua:")?, true)))?,
    };

    if !command.starts_with(char::is_whitespace) && tool == Tool::Lint && !command.is_empty() {
        return None;
    }

    let (word, rest) = split(command);
    let (next, after) = split(rest);

    Some(match (word, next) {
        ("ignore", "start") if is_stylua => (Some(Command::Off(true)), after),
        ("ignore", "end") if is_stylua => (Some(Command::On), after),
        ("ignore", "all") => (Some(Command::IgnoreAll), after),
        ("ignore", _) => (Some(Command::Ignore), rest),
        ("off", _) => (Some(Command::Off(false)), rest),
        ("on", _) => (Some(Command::On), rest),
        _ => (None, rest),
    })
}

fn split(text: &str) -> (&str, &str) {
    let text = text.trim_start();

    text.split_at(text.find(char::is_whitespace).unwrap_or(text.len()))
}

fn rules(text: &str, end: usize) -> Vec<Range<usize>> {
    let start = end - text.len();

    text.split(|character: char| character == ',' || character.is_whitespace())
        .filter(|name| !name.is_empty())
        .map(|name| {
            let offset = start + (name.as_ptr().addr() - text.as_ptr().addr());

            offset..offset + name.len()
        })
        .collect()
}

fn enclosing<'tree>(tree: &'tree Tree<'_>, offset: usize) -> (NodeIndex, &'tree [ListEntry]) {
    let mut result = (tree.root(), [].as_slice());
    let mut current = Some(tree.root());

    while let Some(node) = current {
        let list = match tree.node(node).kind() {
            NodeKind::Block { statements } => Some(statements),

            NodeKind::Table { fields, .. }
            | NodeKind::TypeTable {
                fields,
                element: None,
                ..
            } => Some(fields),

            NodeKind::Class {
                name,
                extends,
                with,
                members,
                ..
            } => {
                let header = with.map_or_else(
                    || tree.node(extends.unwrap_or(name)).span(),
                    |with| tree.token(with).span(),
                );

                (offset >= header.end).then_some(members)
            }

            _ => None,
        };

        if let Some(list) = list {
            result = (node, tree.list(list));
        }

        current = tree.node(node).children().find(|child| {
            let is_only_block =
                node == tree.root() || matches!(tree.node(node).kind(), NodeKind::Do { .. });

            let span = tree.node(*child).span();

            is_only_block
                || is_around(tree, *child, offset)
                || span.start < offset && offset < span.end
        });
    }

    result
}

fn is_around(tree: &Tree<'_>, node: NodeIndex, offset: usize) -> bool {
    if !matches!(tree.node(node).kind(), NodeKind::Block { .. }) {
        return false;
    }

    let tokens = tree.node(node).tokens();

    let start = tokens
        .start
        .get()
        .checked_sub(1)
        .map_or(0, |previous| tree.tokens[previous].span().end);

    start <= offset && offset < tree.token(tokens.end).span().start
}

fn position(tree: &Tree<'_>, entries: &[ListEntry], offset: usize) -> usize {
    entries.partition_point(|entry| tree.node(entry.node).span().start < offset)
}

fn is_inside(tree: &Tree<'_>, entries: &[ListEntry], offset: usize) -> bool {
    position(tree, entries, offset)
        .checked_sub(1)
        .is_some_and(|previous| {
            let ListEntry { node, separator } = entries[previous];

            let end = separator.map_or_else(
                || tree.node(node).span().end,
                |separator| tree.token(separator).span().end,
            );

            offset < end
        })
}
