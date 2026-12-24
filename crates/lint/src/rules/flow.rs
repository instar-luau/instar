use vermis::{
    token::{Keyword, TokenKind},
    tree::{ListEntry, NodeIndex, NodeKind, Tag},
};

use crate::{Rule, context::Context};

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Exit {
    Continue,
    Break,
    Return,
    Error,
}

pub(crate) fn unreachable(context: &mut Context<'_>, statements: &[ListEntry]) {
    if !context.is_enabled(Rule::UnreachableCode) {
        return;
    }

    let reached = statements
        .windows(2)
        .enumerate()
        .find_map(|(position, pair)| Some((position, pair, exit(context, pair[0].node)?)));

    let Some((position, pair, exit)) = reached else {
        return;
    };

    let is_final_return = position + 2 == statements.len()
        && matches!(context.kind(pair[1].node), NodeKind::Return { .. });

    let is_error_call =
        exit == Exit::Error && context.tree.node(pair[0].node).tag() == Tag::CallStatement;

    if is_final_return && is_error_call {
        return;
    }

    context.report(
        Rule::UnreachableCode,
        pair[1].node,
        match exit {
            Exit::Continue => "Nothing after `continue` runs.",
            Exit::Break => "Nothing after `break` runs.",
            Exit::Return => "The code before this always returns.",
            Exit::Error => "The code before this always raises an error.",
        },
    );
}

fn exit(context: &Context<'_>, node: NodeIndex) -> Option<Exit> {
    match context.kind(node) {
        NodeKind::Block { statements } => context
            .list(statements)
            .iter()
            .find_map(|statement| exit(context, statement.node)),

        NodeKind::Do { body, .. } | NodeKind::Else { body, .. } | NodeKind::Branch { body, .. } => {
            exit(context, body)
        }

        NodeKind::If {
            branches,
            otherwise: Some(otherwise),
            ..
        } => context
            .list(branches)
            .iter()
            .map(|branch| branch.node)
            .chain([otherwise])
            .map(|branch| exit(context, branch))
            .min()?,

        NodeKind::Continue { .. } => Some(Exit::Continue),
        NodeKind::Break { .. } => Some(Exit::Break),
        NodeKind::Return { .. } => Some(Exit::Return),
        NodeKind::CallStatement { call } => raises(context, call).then_some(Exit::Error),
        _ => None,
    }
}

fn raises(context: &Context<'_>, call: NodeIndex) -> bool {
    let NodeKind::Call { callee, arguments } = context.kind(call) else {
        return false;
    };

    match context.global(callee) {
        Some(b"error") => true,

        Some(b"assert") => context
            .arguments(arguments)
            .first()
            .is_none_or(|condition| is_boolean(context, condition.node, Keyword::False)),

        _ => false,
    }
}

fn is_boolean(context: &Context<'_>, node: NodeIndex, value: Keyword) -> bool {
    matches!(context.kind(node), NodeKind::Boolean { token }
        if context.token(token) == TokenKind::Keyword(value))
}

pub(crate) fn fallthrough(context: &Context<'_>, node: NodeIndex) -> Option<NodeIndex> {
    match context.kind(node) {
        NodeKind::Block { statements } => {
            let mut last = node;

            for statement in context.list(statements) {
                last = fallthrough(context, statement.node)?;
            }

            Some(last)
        }

        NodeKind::Do { body, .. } | NodeKind::Else { body, .. } | NodeKind::Branch { body, .. } => {
            fallthrough(context, body)
        }

        NodeKind::If {
            branches,
            otherwise,
            ..
        } => context
            .list(branches)
            .iter()
            .find_map(|branch| fallthrough(context, branch.node))
            .or_else(|| match otherwise {
                Some(otherwise) => fallthrough(context, otherwise),
                None => Some(node),
            }),

        NodeKind::Return { .. } => None,
        NodeKind::CallStatement { call } if raises(context, call) => None,

        NodeKind::While {
            condition, body, ..
        } if is_boolean(context, condition, Keyword::True) && !has_break(context, body) => None,

        NodeKind::Repeat {
            condition, body, ..
        } if (is_boolean(context, condition, Keyword::False) && !has_break(context, body))
            || fallthrough(context, body).is_none() =>
        {
            None
        }

        _ => Some(node),
    }
}

fn has_break(context: &Context<'_>, node: NodeIndex) -> bool {
    match context.kind(node) {
        NodeKind::Break { .. } => true,

        NodeKind::Block { statements } => context
            .list(statements)
            .iter()
            .any(|statement| has_break(context, statement.node)),

        NodeKind::Do { body, .. } | NodeKind::Else { body, .. } | NodeKind::Branch { body, .. } => {
            has_break(context, body)
        }

        NodeKind::If {
            branches,
            otherwise,
            ..
        } => context
            .list(branches)
            .iter()
            .map(|branch| branch.node)
            .chain(otherwise)
            .any(|branch| has_break(context, branch)),

        _ => false,
    }
}

pub(crate) fn has_condition_binding(context: &Context<'_>, node: NodeIndex) -> bool {
    let NodeKind::If { branches, .. } = context.kind(node) else {
        return false;
    };

    context.list(branches).first().is_some_and(|branch| {
        matches!(context.kind(branch.node), NodeKind::Branch { condition, .. }
            if matches!(context.tree.node(condition).tag(), Tag::Local | Tag::Constant))
    })
}
