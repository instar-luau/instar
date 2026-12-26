use instar_syntax::unwrap;

use vermis::{
    token::{Symbol, TokenKind},
    tree::{ListEntry, NodeIndex, NodeKind, Tag},
};

use crate::{Rule, context::Context};

pub(crate) fn check(context: &mut Context<'_>, node: NodeIndex) {
    let (targets, values) = match context.kind(node) {
        NodeKind::Assignment {
            targets, values, ..
        }
        | NodeKind::Local {
            bindings: targets,
            values,
            ..
        }
        | NodeKind::Constant {
            bindings: targets,
            values,
            ..
        } => (context.list(targets), context.list(values)),

        NodeKind::CompoundAssignment { target, .. } => return context.mutate(target),
        _ => return,
    };

    if let Some(last) = values.last() {
        let is_open = can_expand(context, last.node)
            || matches!(context.kind(last.node), NodeKind::Nil { .. });

        if values.len() > targets.len() {
            context.report_range(
                Rule::UnbalancedAssignment,
                node,
                context.statement(node),
                "There are more values than names, so some are unused.",
            );
        } else if values.len() < targets.len() && !is_open {
            context.report_range(
                Rule::UnbalancedAssignment,
                node,
                context.statement(node),
                "There are fewer values than names. Add `nil` if the rest should be empty.",
            );
        }
    }

    if !matches!(context.kind(node), NodeKind::Assignment { .. }) {
        return;
    }

    for (position, target) in targets.iter().enumerate() {
        context.mutate(target.node);

        if let Some(value) = values.get(position)
            && context.is_same_name(target.node, value.node)
            && !has_cast(context, value.node)
        {
            context.report(
                Rule::SelfAssignment,
                if targets.len() == 1 {
                    node
                } else {
                    target.node
                },
                "This assignment changes nothing.",
            );
        }
    }
}

pub(crate) fn swaps(context: &mut Context<'_>, statements: &[ListEntry]) {
    if !context.is_enabled(Rule::AlmostSwapped) {
        return;
    }

    for pair in statements.windows(2) {
        if let Some((first, first_value)) = context.assignment(pair[0].node)
            && let Some((second, second_value)) = context.assignment(pair[1].node)
            && context.is_similar(first, second_value)
            && context.is_similar(second, first_value)
            && !context.is_similar(first, second)
            && ![first, second].iter().any(|target| calls(context, *target))
        {
            context.report(
                Rule::AlmostSwapped,
                pair[1].node,
                "The first assignment already replaced this value. Swap with `a, b = b, a`.",
            );
        }
    }
}

fn has_cast(context: &Context<'_>, value: NodeIndex) -> bool {
    let value = context.tree.node(value);
    let is_cast = |node: NodeIndex| context.tree.node(node).tag() == Tag::Assertion;

    value.tag() == Tag::Assertion || value.descendants().any(is_cast)
}

fn calls(context: &Context<'_>, node: NodeIndex) -> bool {
    context
        .tree
        .node(node)
        .descendants()
        .any(|child| matches!(context.tree.node(child).tag(), Tag::Call | Tag::MethodCall))
}

pub(crate) fn can_expand(context: &Context<'_>, node: NodeIndex) -> bool {
    matches!(
        context.kind(node),
        NodeKind::Call { .. } | NodeKind::MethodCall { .. } | NodeKind::Variadic { .. }
    )
}

pub(crate) fn appended(context: &Context<'_>, node: NodeIndex) -> Option<NodeIndex> {
    if let NodeKind::CompoundAssignment {
        target, operator, ..
    } = context.kind(node)
    {
        let is_append = context.token(operator) == TokenKind::Symbol(Symbol::ConcatenateAssignment);

        return is_append.then_some(target);
    }

    let (target, value) = context.assignment(node)?;
    let mut left = unwrap(context.tree, value);
    let mut is_append = false;

    while let NodeKind::Binary {
        left: next,
        operator,
        ..
    } = context.kind(left)
        && context.token(operator) == TokenKind::Symbol(Symbol::Concatenate)
    {
        left = unwrap(context.tree, next);
        is_append = true;
    }

    (is_append && context.is_same_name(target, left)).then_some(target)
}
