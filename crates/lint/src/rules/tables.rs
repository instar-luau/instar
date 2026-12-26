use std::{borrow::Cow, collections::HashMap};

use instar_syntax::{number, string};

use vermis::{
    token::{Symbol, TokenKind},
    tree::{NodeIndex, NodeKind, Tag},
};

use crate::{Rule, context::Context};

const READ: u8 = 1;
const WRITE: u8 = 2;

#[derive(Eq, Hash, PartialEq)]
enum Key<'file> {
    Name(Cow<'file, [u8]>),
    Index(u32),
}

pub(crate) fn mixed(context: &mut Context<'_>, node: NodeIndex) {
    let NodeKind::Table { fields, .. } = context.kind(node) else {
        return;
    };

    let fields = context.list(fields);

    let is_keyed = |field: NodeIndex| {
        matches!(
            context.kind(field),
            NodeKind::TableField { key: Some(_), .. }
        )
    };

    if let Some(first) = fields.first()
        && fields
            .iter()
            .any(|field| is_keyed(field.node) != is_keyed(first.node))
    {
        context.report(
            Rule::MixedTable,
            node,
            "This mixes a list with keys, which `#` does not count.",
        );
    }
}

pub(crate) fn duplicates(context: &mut Context<'_>, node: NodeIndex) {
    let (NodeKind::Table { fields, .. } | NodeKind::TypeTable { fields, .. }) = context.kind(node)
    else {
        return;
    };

    if fields.len() < 2 || !context.is_enabled(Rule::TableLiteral) {
        return;
    }

    let fields = context.list(fields);

    let entries = fields
        .iter()
        .filter(|field| {
            matches!(
                context.kind(field.node),
                NodeKind::TableField { key: None, .. }
            )
        })
        .count() as u32;

    let mut keys = HashMap::with_capacity(fields.len());

    for field in fields {
        let (key, is_name, access) = match context.kind(field.node) {
            NodeKind::TableField {
                key: Some(key),
                opening,
                ..
            } => (key, opening.is_none(), READ | WRITE),

            NodeKind::TypeField {
                key,
                opening,
                access,
                ..
            } => {
                let access = match access {
                    None => READ | WRITE,

                    Some(token)
                        if context.tree.token(token).bytes(context.tree.source) == b"read" =>
                    {
                        READ
                    }

                    Some(_) => WRITE,
                };

                (key, opening.is_none(), access)
            }

            _ => continue,
        };

        let value = if is_name {
            Key::Name(Cow::Borrowed(context.text(key)))
        } else if let Some(name) = string(context.tree, key) {
            Key::Name(name)
        } else if let Some(index) = number(context.tree, key).and_then(whole) {
            Key::Index(index)
        } else {
            continue;
        };

        let is_entry = matches!(value, Key::Index(index) if (1..=entries).contains(&index));
        let known = keys.entry(value).or_insert((key, 0));
        let (first, seen) = *known;

        if is_entry {
            context.report(
                Rule::TableLiteral,
                key,
                "A list entry already has this index.",
            );
        } else if seen & access == 0 {
            known.1 |= access;
        } else if seen != access && seen != READ | WRITE {
            context.report(Rule::TableLiteral, first, "This key is set again below.");
        } else {
            context.report(Rule::TableLiteral, key, "This key is already set above.");
        }
    }
}

#[expect(
    clippy::cast_sign_loss,
    reason = "The number is checked to be in range"
)]
fn whole(value: f64) -> Option<u32> {
    ((0.0..=f64::from(i32::MAX)).contains(&value) && value.fract() == 0.0).then_some(value as u32)
}

pub(crate) fn operations(context: &mut Context<'_>, node: NodeIndex) {
    let NodeKind::Call { callee, arguments } = context.kind(node) else {
        return;
    };

    let Some((b"table", name)) = context.member(callee) else {
        return;
    };

    let arguments: Vec<_> = context
        .arguments(arguments)
        .iter()
        .map(|entry| entry.node)
        .collect();

    let is_zero = |node: NodeIndex| number(context.tree, node) == Some(0.0);

    let (subject, message) = match (name, arguments.as_slice()) {
        (b"insert", [_, position, _, ..]) | (b"remove", [_, position, ..])
            if is_zero(*position) =>
        {
            (*position, "Arrays start at 1.")
        }

        (b"insert", [target, position, _, ..]) if is_length(context, *position, *target) => (
            *position,
            "This inserts before the last item. Leave out the position to append.",
        ),

        (b"insert", [target, position, _, ..])
            if is_length_offset(context, *position, *target, Symbol::Add) =>
        {
            (
                *position,
                "`table.insert` already appends. Leave out the position.",
            )
        }

        (b"remove", [target, position, ..])
            if is_length_offset(context, *position, *target, Symbol::Subtract) =>
        {
            (
                *position,
                "This removes the second-to-last item. Leave out the position to remove the last.",
            )
        }

        (b"move", [_, start, ..]) if arguments.len() > 3 && is_zero(*start) => {
            (*start, "Arrays start at 1.")
        }

        (b"move", [_, _, _, destination, ..]) if is_zero(*destination) => {
            (*destination, "Arrays start at 1.")
        }

        (b"create", [_, value]) => {
            let value = match context.kind(*value) {
                NodeKind::Assertion { expression, .. } => expression,
                _ => *value,
            };

            if context.tree.node(value).tag() != Tag::Table {
                return;
            }

            (
                value,
                "Every item will be this same table. Fill it in a loop.",
            )
        }

        _ => return,
    };

    context.report(Rule::TableOperations, subject, message);
}

fn is_length(context: &Context<'_>, node: NodeIndex, target: NodeIndex) -> bool {
    matches!(context.kind(node), NodeKind::Unary { operator, operand }
        if context.token(operator) == TokenKind::Symbol(Symbol::Length)
            && context.is_similar(operand, target))
}

fn is_length_offset(
    context: &Context<'_>,
    node: NodeIndex,
    target: NodeIndex,
    expected: Symbol,
) -> bool {
    matches!(context.kind(node), NodeKind::Binary { left, operator, right }
        if context.token(operator) == TokenKind::Symbol(expected)
            && is_length(context, left, target)
            && number(context.tree, right) == Some(1.0))
}
