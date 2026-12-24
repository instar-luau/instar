use instar_syntax::{arithmetic, unwrap};

use vermis::{
    token::{Symbol, TokenKind},
    tree::{NodeIndex, NodeKind},
};

use super::assignments::appended;
use crate::{Rule, context::Context};

const MATHEMATICS: &[&[u8]] = &[
    b"abs", b"ceil", b"cos", b"exp", b"floor", b"sin", b"sqrt", b"tan",
];

#[derive(Default)]
pub(crate) struct Repeats {
    nodes: Vec<NodeIndex>,
}

impl Repeats {
    pub(crate) fn call(&mut self, context: &Context<'_>, node: NodeIndex) {
        if context.is_enabled(Rule::LoopInvariantCall)
            && let NodeKind::Call { callee, arguments } = context.kind(node)
            && let Some((b"math", name)) = context.member(callee)
            && MATHEMATICS.contains(&name)
            && let [argument] = context.arguments(arguments)
            && arithmetic(context.tree, context.value(argument.node)).is_some_and(f64::is_finite)
        {
            self.nodes.push(node);
        }
    }

    pub(crate) fn assignment(&mut self, context: &Context<'_>, node: NodeIndex) {
        if context.is_enabled(Rule::StringConcatInLoop) && appended(context, node).is_some() {
            self.nodes.push(node);
        }
    }

    pub(crate) fn leave_function(&mut self, context: &Context<'_>, node: NodeIndex) {
        let first = context.tree.node(node).descendants().next();
        let first = first.unwrap_or(node).get();

        self.nodes.truncate(
            self.nodes
                .partition_point(|candidate| candidate.get() < first),
        );
    }

    pub(crate) fn leave_loop(&mut self, context: &mut Context<'_>, node: NodeIndex) {
        let Some(body) = body(context, node) else {
            return;
        };

        let first = context.tree.node(body).descendants().next();
        let first = first.unwrap_or(body).get();
        let position = |limit| self.nodes.partition_point(|node| node.get() < limit);

        for node in self.nodes.splice(position(first)..position(body.get()), []) {
            let is_local = |name: NodeIndex| {
                context
                    .binding(unwrap(context.tree, name))
                    .is_some_and(|index| {
                        let declaration = context.names.binding(index).declaration.get();

                        (first..body.get()).contains(&declaration)
                    })
            };

            if let Some(target) = appended(context, node) {
                if !is_local(target) {
                    context.report(
                        Rule::StringConcatInLoop,
                        node,
                        "This copies the whole string each time. Collect the parts and use `table.concat`.",
                    );
                }
            } else if let NodeKind::Call { arguments, .. } = context.kind(node)
                && !is_local(context.arguments(arguments)[0].node)
            {
                context.report(
                    Rule::LoopInvariantCall,
                    node,
                    "This has the same result each time. Compute it before the loop.",
                );
            }
        }
    }
}

fn body(context: &Context<'_>, node: NodeIndex) -> Option<NodeIndex> {
    match context.kind(node) {
        NodeKind::While { body, .. }
        | NodeKind::Repeat { body, .. }
        | NodeKind::NumericFor { body, .. }
        | NodeKind::GenericFor { body, .. } => Some(body),

        _ => None,
    }
}

pub(crate) fn check(context: &mut Context<'_>, node: NodeIndex) {
    let Some(body) = body(context, node) else {
        return;
    };

    if context.statements(body).is_empty() {
        context.report_header(Rule::EmptyLoop, node, body, "This loop does nothing.");
    }

    match context.kind(node) {
        NodeKind::NumericFor {
            step: Some(step), ..
        } => {
            if arithmetic(context.tree, step) == Some(0.0) {
                context.report(
                    Rule::ZeroStepLoop,
                    step,
                    "A loop with step 0 never advances.",
                );
            }
        }

        NodeKind::NumericFor { start, end, .. } => range(context, start, end),
        NodeKind::GenericFor { .. } => copy(context, node, body),
        _ => {}
    }
}

fn range(context: &mut Context<'_>, start: NodeIndex, end: NodeIndex) {
    let is_length = |node| {
        matches!(context.kind(node), NodeKind::Unary { operator, .. }
            if context.token(operator) == TokenKind::Symbol(Symbol::Length))
    };

    let first = instar_syntax::number(context.tree, start);
    let last = instar_syntax::number(context.tree, end);

    let message = match (first, last) {
        (Some(first), Some(last)) if first > last => {
            "This loop never runs. Add step `-1` to count down."
        }

        #[expect(clippy::float_cmp, reason = "Luau compares numbers exactly")]
        (Some(first), Some(last)) if first + (last - first).floor() != last => {
            "Steps of 1 never reach the end of this range."
        }

        (None, Some(0.0 | 1.0)) if is_length(start) => "Add step `-1` to count down.",
        (Some(0.0), None) if is_length(end) => "Arrays start at 1.",
        _ => return,
    };

    let range = context.file.node(start).start..context.file.node(end).end;

    context.report_range(Rule::ForRange, start, range, message);
}

fn copy(context: &mut Context<'_>, node: NodeIndex, body: NodeIndex) {
    if context.is_enabled(Rule::ManualTableClone) && is_copy(context, node) == Some(true) {
        context.report_header(
            Rule::ManualTableClone,
            node,
            body,
            "`table.clone` does the same.",
        );
    }
}

fn is_copy(context: &Context<'_>, node: NodeIndex) -> Option<bool> {
    let NodeKind::GenericFor {
        bindings,
        values,
        body,
        ..
    } = context.kind(node)
    else {
        return None;
    };

    let ([key, value], [iterator], [statement]) = (
        context.list(bindings),
        context.list(values),
        context.statements(body),
    ) else {
        return None;
    };

    let NodeKind::Call { callee, arguments } = context.kind(iterator.node) else {
        return None;
    };

    let (target, assigned) = context.assignment(statement.node)?;

    let NodeKind::Index {
        receiver,
        key: index,
        ..
    } = context.kind(target)
    else {
        return None;
    };

    let name = |node| match context.kind(node) {
        NodeKind::Binding { name, .. } => name,
        _ => node,
    };

    let copied = context.names.binding(context.binding(receiver)?).value?;

    let is_empty =
        matches!(context.kind(copied), NodeKind::Table { fields, .. } if fields.is_empty());

    Some(
        is_empty
            && context.global(callee) == Some(b"pairs")
            && context.arguments(arguments).len() == 1
            && context.is_same_name(name(key.node), index)
            && context.is_same_name(name(value.node), assigned)
            && !context.usage(context.binding(receiver)?).is_reassigned(),
    )
}
