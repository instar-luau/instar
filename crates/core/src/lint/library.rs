use vermis::{
    token::{Symbol, TokenKind},
    tree::{NodeIndex, NodeKind, Tree},
};

use crate::{
    lint::{
        calls::arguments_list,
        context::Context,
        expression::is_similar,
        formats,
        symbols::{Deprecation, deprecation},
    },
    syntax::expression::number,
};

const TABLE_REUSE: &str = "`table.create` with a table literal reuses one object for every element; consider a loop instead.";

pub(super) fn check(context: &mut Context<'_, '_>, node: NodeIndex) {
    if context.is_active(&["FormatString"]) {
        formats::check(context, node);
    }

    let tree = context.tree;

    match tree.node(node).kind {
        NodeKind::Field { name, .. } if context.is_active(&["DeprecatedApi"]) => {
            let field = String::from_utf8_lossy(tree.text(name));

            let replacement = match &*field {
                "getn" => Some("#"),
                "foreach" | "foreachi" => None,
                _ => return,
            };

            if context
                .bindings()
                .is_global(tree, node, &format!("table.{field}"))
            {
                let message = message(
                    "Member",
                    &format!("table.{field}"),
                    &Deprecation {
                        replacement: replacement.map(str::to_owned),
                        reason: None,
                    },
                );

                context.emit(node, "DeprecatedApi", &message);
            }
        }

        NodeKind::Call { callee, arguments } => {
            let arguments = arguments_list(tree, arguments);

            if context.is_active(&["DeprecatedApi"])
                && let Some(first) = arguments.first()
                && matches!(tree.node(*first).kind, NodeKind::Number { .. })
            {
                if context.bindings().is_free(tree, callee, "getfenv") {
                    context.emit(
                        node,
                        "DeprecatedApi",
                        "Function `getfenv` is deprecated; consider `debug.info` instead.",
                    );
                } else if context.bindings().is_free(tree, callee, "setfenv") {
                    context.emit(node, "DeprecatedApi", "Function `setfenv` is deprecated.");
                }
            }

            if context.is_active(&["TableOperations"])
                && let NodeKind::Field { receiver, name, .. } = tree.node(callee).kind
                && context.bindings().is_free(tree, receiver, "table")
            {
                table(context, tree.text(name), &arguments);
            }
        }

        _ => {}
    }
}

fn table(context: &mut Context<'_, '_>, name: &[u8], arguments: &[NodeIndex]) {
    let tree = context.tree;
    let is_zero = |node| is_constant(tree, node, 0.0);
    let base = "uses index 0 but arrays are 1-based; did you mean 1 instead?";

    match (name, arguments) {
        (b"insert", [target, position, _, ..]) => {
            if is_zero(*position) {
                context.emit(
                    *position,
                    "TableOperations",
                    &format!("`table.insert` {base}"),
                );
            }

            if is_length(context, *position, *target) {
                context.emit(
                    *position,
                    "TableOperations",
                    "`table.insert` inserts the value before the last element; remove the position or parenthesize it to silence.",
                );
            }

            if offset(context, *position, *target, Symbol::Add) {
                context.emit(
                    *position,
                    "TableOperations",
                    "`table.insert` appends the value; remove the position for efficiency.",
                );
            }
        }

        (b"remove", [target, position, ..]) => {
            if is_zero(*position) {
                context.emit(
                    *position,
                    "TableOperations",
                    &format!("`table.remove` {base}"),
                );
            }

            if offset(context, *position, *target, Symbol::Subtract) {
                context.emit(
                    *position,
                    "TableOperations",
                    "`table.remove` removes the value before the last element; remove the position or parenthesize it to silence.",
                );
            }
        }

        (b"move", [_, start, _, destination, ..]) => {
            if let Some(index) = [*start, *destination]
                .into_iter()
                .find(|node| is_zero(*node))
            {
                context.emit(index, "TableOperations", &format!("`table.move` {base}"));
            }
        }

        (b"create", [_, value]) => match tree.node(*value).kind {
            NodeKind::Table { .. } => context.emit(*value, "TableOperations", TABLE_REUSE),

            NodeKind::Assertion { expression, .. }
                if matches!(tree.node(expression).kind, NodeKind::Table { .. }) =>
            {
                context.emit(expression, "TableOperations", TABLE_REUSE);
            }

            _ => {}
        },

        _ => {}
    }
}

fn is_constant(tree: &Tree<'_>, node: NodeIndex, value: f64) -> bool {
    matches!(tree.node(node).kind, NodeKind::Number { .. }) && number(tree, node) == Some(value)
}

fn is_length(context: &Context<'_, '_>, node: NodeIndex, target: NodeIndex) -> bool {
    let tree = context.tree;

    matches!(tree.node(node).kind, NodeKind::Unary { operator, operand }
        if tree.token(operator).kind == TokenKind::Symbol(Symbol::Length)
            && is_similar(context, operand, target))
}

fn offset(context: &Context<'_, '_>, node: NodeIndex, target: NodeIndex, operator: Symbol) -> bool {
    let tree = context.tree;

    matches!(tree.node(node).kind, NodeKind::Binary { left, operator: token, right }
        if tree.token(token).kind == TokenKind::Symbol(operator)
            && is_length(context, left, target)
            && is_constant(tree, right, 1.0))
}

pub(super) fn deprecations(context: &mut Context<'_, '_>) {
    let tree = context.tree;
    let bindings = context.bindings();

    for local in &bindings.locals {
        let Some(function) = local.value else {
            continue;
        };

        if let NodeKind::Function { attributes, .. } = tree.node(function).kind
            && let Some(deprecation) = deprecation(tree, attributes)
        {
            report(context, &local.reads, function, &local.name, &deprecation);
        }
    }

    for (name, global) in &bindings.globals {
        let function = global
            .definition
            .and_then(|definition| bindings.parents[definition.get()])
            .and_then(|parent| match tree.node(parent).kind {
                NodeKind::FunctionName { .. } => bindings.parents[parent.get()],
                _ => Some(parent),
            })
            .filter(|parent| matches!(tree.node(*parent).kind, NodeKind::Function { .. }));

        let deprecation = match function.map(|function| &tree.node(function).kind) {
            Some(NodeKind::Function { attributes, .. }) => deprecation(tree, *attributes),
            _ if global.writes.is_empty() => context.symbols.deprecated.get(name).cloned(),
            _ => None,
        };

        if let Some(deprecation) = deprecation {
            let reads: Vec<_> = global
                .references
                .iter()
                .copied()
                .filter(|reference| !global.writes.contains(reference))
                .collect();

            report(
                context,
                &reads,
                function.unwrap_or(tree.root),
                name,
                &deprecation,
            );
        }
    }
}

fn report(
    context: &mut Context<'_, '_>,
    reads: &[NodeIndex],
    function: NodeIndex,
    name: &str,
    deprecation: &Deprecation,
) {
    let body = context.tree.node(function).span;
    let message = message("Function", name, deprecation);

    for read in reads {
        let span = context.tree.node(*read).span;

        if function == context.tree.root || !(body.start <= span.start && span.end <= body.end) {
            context.emit(*read, "DeprecatedApi", &message);
        }
    }
}

fn message(kind: &str, name: &str, deprecation: &Deprecation) -> String {
    let replacement = deprecation
        .replacement
        .as_ref()
        .map_or_default(|replacement| format!("; use `{replacement}` instead"));

    let reason = deprecation
        .reason
        .as_ref()
        .map_or_default(|reason| format!(" {reason}"));

    format!("{kind} `{name}` is deprecated{replacement}.{reason}")
}
