use instar_syntax::unwrap;

use vermis::{
    token::{Keyword, TokenKind},
    tree::{ListEntry, NodeIndex, NodeKind},
};

use super::{conditions, flow};
use crate::{Rule, context::Context};

pub(crate) fn check(context: &mut Context<'_>, node: NodeIndex) {
    let NodeKind::If {
        branches,
        otherwise,
        ..
    } = context.kind(node)
    else {
        return;
    };

    let branches: Vec<_> = context
        .list(branches)
        .iter()
        .filter_map(|entry| match context.kind(entry.node) {
            NodeKind::Branch {
                condition, body, ..
            } => Some((entry.node, condition, body)),

            _ => None,
        })
        .collect();

    let last = otherwise.map(|otherwise| match context.kind(otherwise) {
        NodeKind::Else { body, .. } => body,
        _ => otherwise,
    });

    let bodies = branches
        .iter()
        .map(|(branch, _, body)| (*branch, *body))
        .chain(otherwise.zip(last));

    for (branch, body) in bodies {
        if context.statements(body).is_empty() {
            context.report_header(Rule::EmptyIf, branch, body, "This branch does nothing.");
        }
    }

    if branches.len() > 1 {
        let chain: Vec<_> = branches
            .iter()
            .map(|(_, condition, _)| *condition)
            .collect();

        conditions::duplicates(context, &chain);
    }

    let first = branches[0].2;

    let Some((otherwise, last)) = otherwise.zip(last) else {
        if let ([_], [inner]) = (branches.as_slice(), context.statements(first))
            && is_lone(context, *inner)
        {
            context.report_header(
                Rule::CollapsibleIf,
                node,
                first,
                "Join both conditions with `and`.",
            );
        }

        return;
    };

    let statements = context.statements(first);

    let is_same = |others: &[ListEntry]| {
        others.len() == statements.len()
            && statements
                .iter()
                .zip(others)
                .all(|(left, right)| context.is_similar(left.node, right.node))
    };

    if !statements.is_empty()
        && branches
            .iter()
            .map(|(_, _, body)| *body)
            .chain([last])
            .all(|body| is_same(context.statements(body)))
    {
        context.report_header(
            Rule::IfSameThenElse,
            node,
            first,
            "Every branch does the same thing.",
        );
    }

    if branches.iter().all(|(_, _, body)| {
        context.statements(*body).last().is_some_and(|statement| {
            matches!(context.kind(statement.node), NodeKind::Return { .. })
        })
    }) {
        context.report_header(
            Rule::ElseAfterReturn,
            otherwise,
            last,
            "Every earlier branch returns, so this does not need `else`.",
        );
    }

    let [(_, condition, _)] = branches.as_slice() else {
        return;
    };

    if matches!(context.kind(unwrap(context.tree, *condition)), NodeKind::Unary { operator, .. }
        if context.token(operator) == TokenKind::Keyword(Keyword::Not))
    {
        context.report(
            Rule::NegatedCondition,
            *condition,
            "Swap the branches and remove `not`.",
        );
    }

    if let ([left], [right]) = (statements, context.statements(last))
        && let Some((left, _)) = context.assignment(left.node)
        && let Some((right, _)) = context.assignment(right.node)
        && context.binding(left).is_some()
        && context.is_same_name(left, right)
    {
        context.report_header(
            Rule::IfExpressionAssignment,
            node,
            first,
            "Both branches assign the same local. Assign an `if` expression instead.",
        );
    }
}

fn is_lone(context: &Context<'_>, statement: ListEntry) -> bool {
    matches!(context.kind(statement.node), NodeKind::If { branches, otherwise: None, .. }
        if branches.len() == 1)
        && !flow::has_condition_binding(context, statement.node)
}
