use instar_syntax::{arithmetic, string, unwrap};
use vermis::tree::{NodeIndex, NodeKind};

use crate::{Rule, context::Context};

pub(crate) fn constructors(context: &mut Context<'_>, node: NodeIndex) {
    let NodeKind::Call { callee, arguments } = context.kind(node) else {
        return;
    };

    let Some((library, b"new")) = context.member(callee) else {
        return;
    };

    if !context.symbols.has_value(library) {
        return;
    }

    let arguments = context.arguments(arguments);
    let number = |position: usize| arithmetic(context.tree, arguments[position].node);

    match library {
        b"Color3" => {
            if (0..arguments.len())
                .any(|position| number(position).is_some_and(|value| !(0.0..=1.0).contains(&value)))
            {
                context.report(
                    Rule::RobloxIncorrectColor3NewBounds,
                    node,
                    "`Color3.new` takes numbers from 0 to 1. Use `Color3.fromRGB` for 0 to 255.",
                );
            }
        }

        b"UDim2" if arguments.len() == 2 => {
            if number(0).is_some() || number(1).is_some() {
                context.report(
                    Rule::RobloxSuspiciousUdim2New,
                    node,
                    "Two numbers only set the X axis. Pass four numbers, or use `UDim2.fromScale` or `UDim2.fromOffset`.",
                );
            }
        }

        b"UDim2" if arguments.len() == 4 => {
            if (0..4).all(|position| number(position) == Some(0.0)) {
                return;
            }

            let message = if number(1) == Some(0.0) && number(3) == Some(0.0) {
                "Both offsets are 0. Use `UDim2.fromScale`."
            } else if number(0) == Some(0.0) && number(2) == Some(0.0) {
                "Both scales are 0. Use `UDim2.fromOffset`."
            } else {
                return;
            };

            context.report(Rule::RobloxManualFromscaleOrFromoffset, node, message);
        }

        _ => {}
    }
}

pub(crate) fn players(context: &mut Context<'_>, node: NodeIndex) {
    let NodeKind::MethodCall {
        receiver, method, ..
    } = context.kind(node)
    else {
        return;
    };

    if context.text(method) != b"GetChildren" {
        return;
    }

    if let NodeKind::MethodCall {
        receiver,
        method,
        arguments,
        ..
    } = context.kind(context.value(receiver))
        && context.text(method) == b"GetService"
        && context.global(receiver) == Some(b"game")
        && let [service] = context.arguments(arguments)
        && string(context.tree, unwrap(context.tree, service.node)).as_deref() == Some(b"Players")
    {
        context.report(
            Rule::RobloxPreferGetPlayers,
            node,
            "This can include instances that are not players. Use `Players:GetPlayers()`.",
        );
    }
}
