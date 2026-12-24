use instar_syntax::{truth, unwrap};

use vermis::{
    token::{Keyword, Symbol, TokenKind},
    tree::{NodeIndex, NodeKind, Tag},
};

use crate::{Rule, context::Context};

const DISTANCE: usize = 5;

pub(crate) fn check(context: &mut Context<'_>, node: NodeIndex) {
    let (condition, is_loop) = match context.kind(node) {
        NodeKind::Branch { condition, .. } => (condition, false),

        NodeKind::Conditional { condition, .. } => {
            alternatives(context, node);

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

fn alternatives(context: &mut Context<'_>, node: NodeIndex) {
    let mut chain = Vec::new();
    let mut head = node;

    while let NodeKind::Conditional {
        condition, falsy, ..
    } = context.kind(head)
    {
        chain.push(condition);
        head = falsy;
    }

    if chain.len() > 1 {
        duplicates(context, &chain);
    }
}

pub(crate) fn duplicates(context: &mut Context<'_>, conditions: &[NodeIndex]) {
    if !context.is_enabled(Rule::DuplicateCondition) {
        return;
    }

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
    let is_opaque = |node| {
        matches!(
            context.tree.node(node).tag(),
            Tag::Function | Tag::Local | Tag::Constant
        )
    };

    !is_opaque(condition) && !context.tree.node(condition).descendants().any(is_opaque)
}
