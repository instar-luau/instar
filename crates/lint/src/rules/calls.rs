use instar_syntax::{string, unwrap};
use vermis::tree::{NodeIndex, NodeKind};

use super::operators;
use crate::{Rule, context::Context};

const MATHEMATICS: &[&[u8]] = &[
    b"abs", b"ceil", b"cos", b"exp", b"floor", b"log", b"max", b"min", b"sin", b"sqrt", b"tan",
];

const TEXT: &[&[u8]] = &[
    b"format", b"len", b"lower", b"rep", b"reverse", b"sub", b"upper",
];

const TABLES: &[&[u8]] = &[b"clone", b"concat", b"find"];
const MUTATORS: &[&[u8]] = &[b"clear", b"insert", b"move", b"remove", b"sort"];
const INSTANCES: &[&[u8]] = &[b"game", b"script", b"workspace"];

pub(crate) fn call(context: &mut Context<'_>, node: NodeIndex) {
    let NodeKind::Call { callee, arguments } = context.kind(node) else {
        return;
    };

    let arguments = context.arguments(arguments);

    if let Some((b"table", name)) = context.member(callee)
        && MUTATORS.contains(&name)
        && let Some(target) = arguments.first()
    {
        context.mark_mutated(target.node);
    }

    match context.global(callee) {
        Some(b"type" | b"typeof") => {
            if let [argument] = arguments
                && let NodeKind::Binary { operator, .. } =
                    context.kind(unwrap(context.tree, argument.node))
                && operators::is_comparison(context.token(operator))
            {
                context.report(
                    Rule::TypeCheckInsideCall,
                    node,
                    "This is the type of a comparison. Compare the result instead: `type(x) == \"number\"`.",
                );
            }
        }

        Some(b"require") => {
            let [argument] = arguments else {
                return context.report(
                    Rule::NonConstRequire,
                    node,
                    "`require` takes one path or instance.",
                );
            };

            import(context, node, argument.node);
        }

        _ => {}
    }
}

fn import(context: &mut Context<'_>, node: NodeIndex, argument: NodeIndex) {
    let value = context.value(argument);

    let Some(path) = string(context.tree, value) else {
        if !is_instance(context, value) {
            context.report(
                Rule::NonConstRequire,
                node,
                "Only known paths and instances can be followed.",
            );
        }

        return;
    };

    let path = String::from_utf8_lossy(&path);

    if let Some(reason) = context.options.restricted_paths.get(&*path) {
        context.report(
            Rule::RestrictedModulePaths,
            argument,
            format!("`{path}` is restricted. {reason}"),
        );
    }
}

fn is_instance(context: &Context<'_>, node: NodeIndex) -> bool {
    let node = context.value(node);

    match context.kind(node) {
        NodeKind::Name { .. } => context
            .global(node)
            .is_some_and(|name| INSTANCES.contains(&name)),

        NodeKind::Field { receiver, .. } => is_instance(context, receiver),

        NodeKind::Index { receiver, key, .. } => {
            string(context.tree, key).is_some() && is_instance(context, receiver)
        }

        NodeKind::MethodCall {
            receiver,
            method,
            arguments,
            ..
        } => {
            matches!(
                context.text(method),
                b"FindFirstChild" | b"GetService" | b"WaitForChild"
            ) && context
                .arguments(arguments)
                .first()
                .is_some_and(|name| string(context.tree, name.node).is_some())
                && is_instance(context, receiver)
        }

        _ => false,
    }
}

pub(crate) fn discarded(context: &mut Context<'_>, node: NodeIndex) {
    let NodeKind::CallStatement { call } = context.kind(node) else {
        return;
    };

    let NodeKind::Call { callee, .. } = context.kind(call) else {
        return;
    };

    if is_protected(context, callee) {
        context.report(
            Rule::IgnoredPcallResult,
            call,
            "Errors in this call go unnoticed. Check whether it succeeded.",
        );
    }

    let Some((library, name)) = context.member(callee) else {
        return;
    };

    let functions = match library {
        b"math" => MATHEMATICS,
        b"string" => TEXT,
        b"table" => TABLES,
        _ => return,
    };

    if functions.contains(&name) {
        context.report(
            Rule::MustUse,
            call,
            format!(
                "`{}` only returns a value, and nothing uses it.",
                context.name(callee)
            ),
        );
    }
}

pub(crate) fn is_protected(context: &Context<'_>, callee: NodeIndex) -> bool {
    matches!(context.global(callee), Some(b"pcall" | b"xpcall"))
}
