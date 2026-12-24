use instar_syntax::{Access, BindingKind, Target};
use vermis::tree::{NodeIndex, NodeKind};

use crate::{Deprecation, Rule, context::Context, symbols::deprecation};

pub(crate) fn member(context: &mut Context<'_>, node: NodeIndex) {
    let message = match context.member(node) {
        Some((b"table", b"getn")) => "`table.getn` is deprecated. Use `#` instead.",
        Some((b"table", b"foreach")) => "`table.foreach` is deprecated. Use a `for` loop instead.",

        Some((b"table", b"foreachi")) => {
            "`table.foreachi` is deprecated. Use a `for` loop instead."
        }

        _ => return,
    };

    context.report(Rule::DeprecatedApi, node, message);
}

pub(crate) fn environments(context: &mut Context<'_>, node: NodeIndex) {
    let NodeKind::Call { callee, arguments } = context.kind(node) else {
        return;
    };

    let message = match context.global(callee) {
        Some(b"getfenv") => "`getfenv` is deprecated. Try `debug.info` instead.",
        Some(b"setfenv") => "`setfenv` is deprecated.",
        _ => return,
    };

    if let Some(level) = context.arguments(arguments).first()
        && matches!(context.kind(level.node), NodeKind::Number { .. })
    {
        context.report(Rule::DeprecatedApi, node, message);
    }
}

pub(crate) fn functions(context: &mut Context<'_>) {
    if !context.is_enabled(Rule::DeprecatedApi) {
        return;
    }

    let mut deprecated = Vec::new();

    for (index, binding) in context.names.bindings() {
        if binding.kind == BindingKind::Function
            && let NodeKind::Function { attributes, .. } = context.kind(binding.declaration)
            && let Some(deprecation) = deprecation(context.tree, attributes)
        {
            deprecated.push((
                Target::Binding(index),
                Some(binding.declaration),
                deprecation,
            ));
        }
    }

    for (index, global) in context.names.globals() {
        let target = Target::Global(index);

        if let Some(function) = context.definition(index) {
            if let NodeKind::Function { attributes, .. } = context.kind(function)
                && let Some(deprecation) = deprecation(context.tree, attributes)
            {
                deprecated.push((target, Some(function), deprecation));
            }
        } else if context.global(global.name).is_some()
            && let Some(deprecation) = context.symbols.deprecation(context.text(global.name))
        {
            deprecated.push((target, None, deprecation.clone()));
        }
    }

    for (target, function, deprecation) in deprecated {
        report(context, target, function, &deprecation);
    }
}

fn report(
    context: &mut Context<'_>,
    target: Target,
    function: Option<NodeIndex>,
    deprecation: &Deprecation,
) {
    let body = function.map(|function| context.file.node(function));

    for used in context.names.uses(target) {
        let range = context.file.node(used.node);

        let is_recursive = body
            .as_ref()
            .is_some_and(|body| body.contains(&range.start));

        if used.access != Access::Read || is_recursive {
            continue;
        }

        let mut message = format!("`{}` is deprecated.", context.name(used.node));

        if let Some(replacement) = &deprecation.replacement {
            message.push_str(" Use `");
            message.push_str(replacement);
            message.push_str("` instead.");
        }

        if let Some(reason) = &deprecation.reason {
            message.push(' ');
            message.push_str(reason);
        }

        context.report(Rule::DeprecatedApi, used.node, message);
    }
}
