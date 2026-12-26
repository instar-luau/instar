use std::cmp::Reverse;

use instar_syntax::{truth, unwrap};

use vermis::{
    token::{Keyword, Symbol, TokenKind},
    tree::{NodeIndex, NodeKind, Tag},
};

use super::operators::{AND, OR, has_operator};
use crate::{Rule, context::Context};

const DISTANCE: usize = 5;

pub(crate) fn check(context: &mut Context<'_>, node: NodeIndex) {
    let (condition, is_loop) = match context.kind(node) {
        NodeKind::Branch { condition, .. } | NodeKind::Conditional { condition, .. } => {
            (condition, false)
        }

        NodeKind::While { condition, .. } | NodeKind::Repeat { condition, .. } => (condition, true),

        _ => return,
    };

    let value = unwrap(context.tree, condition);
    let is_endless = is_loop && matches!(context.kind(value), NodeKind::Boolean { .. });

    if !is_endless && let Some(is_true) = truth(context.tree, value) {
        context.report(
            Rule::ConstantCondition,
            condition,
            if is_true {
                "This condition always succeeds."
            } else {
                "This condition always fails."
            },
        );
    }

    let tested = match context.kind(value) {
        NodeKind::Unary { operator, operand }
            if context.token(operator) == TokenKind::Keyword(Keyword::Not) =>
        {
            unwrap(context.tree, operand)
        }

        _ => value,
    };

    if matches!(context.kind(tested), NodeKind::Unary { operator, .. }
        if context.token(operator) == TokenKind::Symbol(Symbol::Length))
    {
        context.report(
            Rule::LengthAsCondition,
            condition,
            "Zero counts as true. Compare the length with a number.",
        );
    }

    if matches!(context.kind(condition), NodeKind::Group { .. }) {
        context.report(
            Rule::ParenthesizedConditions,
            condition,
            "Conditions do not need parentheses.",
        );
    }
}

pub(crate) fn repeated(context: &mut Context<'_>) {
    if !context.is_enabled(Rule::DuplicateCondition) {
        return;
    }

    let mut nodes: Vec<_> = context
        .tree
        .nodes()
        .filter(|node| match context.kind(*node) {
            NodeKind::Binary { operator, .. } => matches!(context.token(operator), AND | OR),
            NodeKind::If { branches, .. } => branches.len() > 1,
            NodeKind::Conditional { .. } => true,
            _ => false,
        })
        .collect();

    nodes.sort_unstable_by_key(|node| {
        let tokens = context.tree.node(*node).tokens();

        (tokens.start.get(), Reverse(tokens.end.get()))
    });

    let mut chain = Vec::new();
    let mut end = 0;
    let mut ternary = None;

    for node in nodes {
        let tokens = context.tree.node(node).tokens();

        if tokens.start.get() < end || ternary == Some(node) {
            continue;
        }

        chain.clear();

        match context.kind(node) {
            NodeKind::Binary { left, operator, .. } => {
                let operator = context.token(operator);

                if operator == OR && is_pair(context, left) {
                    ternary = Some(left);

                    continue;
                }

                operands(context, node, operator, &mut chain);
                end = tokens.end.get();
            }

            NodeKind::If { branches, .. } => {
                chain.extend(context.list(branches).iter().filter_map(|entry| {
                    match context.kind(entry.node) {
                        NodeKind::Branch { condition, .. } => Some(condition),
                        _ => None,
                    }
                }));
            }

            _ => {
                let mut head = node;

                while let NodeKind::Conditional {
                    condition, falsy, ..
                } = context.kind(head)
                {
                    chain.push(condition);
                    head = falsy;
                }
            }
        }

        chain.retain(|condition| {
            !matches!(
                context.tree.node(*condition).tag(),
                Tag::Local | Tag::Constant
            )
        });

        duplicates(context, &chain);
    }
}

fn is_pair(context: &Context<'_>, node: NodeIndex) -> bool {
    matches!(context.kind(node), NodeKind::Binary { left, operator, right }
        if context.token(operator) == AND
            && !has_operator(context, left, AND)
            && !has_operator(context, right, AND))
}

fn operands(
    context: &Context<'_>,
    node: NodeIndex,
    expected: TokenKind,
    chain: &mut Vec<NodeIndex>,
) {
    match context.kind(node) {
        NodeKind::Binary {
            left,
            operator,
            right,
        } if context.token(operator) == expected => {
            operands(context, left, expected, chain);
            operands(context, right, expected, chain);
        }

        NodeKind::Group { expression, .. } => operands(context, expression, expected, chain),
        _ => chain.push(node),
    }
}

fn duplicates(context: &mut Context<'_>, conditions: &[NodeIndex]) {
    for (position, condition) in conditions.iter().enumerate() {
        let earlier = &conditions[position.saturating_sub(DISTANCE)..position];

        if earlier
            .iter()
            .any(|earlier| context.is_similar(*earlier, *condition))
            && is_repeatable(context, *condition)
        {
            context.report(
                Rule::DuplicateCondition,
                *condition,
                "An earlier condition already checks this.",
            );
        }
    }
}

fn is_repeatable(context: &Context<'_>, condition: NodeIndex) -> bool {
    let is_function = |node| context.tree.node(node).tag() == Tag::Function;

    !is_function(condition) && !context.tree.node(condition).descendants().any(is_function)
}
