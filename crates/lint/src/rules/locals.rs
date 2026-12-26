use instar_syntax::{Access, Binding, BindingIndex, BindingKind, Space, Target, unwrap};

use vermis::{
    token::{Keyword, TokenKind},
    tree::{NodeIndex, NodeKind, Tag},
};

use super::{assignments::can_expand, calls::is_protected, globals::is_placeholder_read};
use crate::{Rule, context::Context};

pub(crate) fn check(context: &mut Context<'_>) {
    for (index, binding) in context.names.bindings() {
        if binding.kind == BindingKind::Receiver {
            receiver(context, index, binding);
        }

        if !matches!(
            binding.kind,
            BindingKind::Variable
                | BindingKind::Function
                | BindingKind::Class
                | BindingKind::Parameter
                | BindingKind::Loop
        ) {
            continue;
        }

        let Some(name) = binding.name else {
            continue;
        };

        unused(context, index, binding, name);
        shadowing(context, index, binding, name);
        constants(context, index, binding, name);

        if binding.kind == BindingKind::Variable {
            uninitialized(context, index, binding, name);
            unchecked(context, index, binding, name);
        }

        if context.text(name) == b"_" {
            for used in context.names.uses(Target::Binding(index)) {
                if is_placeholder_read(context, used) {
                    context.report(
                        Rule::PlaceholderRead,
                        used.node,
                        "`_` marks values to ignore. Give this one a name.",
                    );
                }
            }
        }
    }
}

fn unused(context: &mut Context<'_>, index: BindingIndex, binding: &Binding, name: NodeIndex) {
    if binding.is_exported || context.usage(index).is_used() {
        return;
    }

    let category = match binding.kind {
        BindingKind::Parameter if !context.options.unused.parameters => return,
        BindingKind::Loop if !context.options.unused.loop_variables => return,
        BindingKind::Parameter => "Parameter",
        BindingKind::Loop => "Loop variable",
        BindingKind::Function => "Function",
        BindingKind::Class => "Class",
        BindingKind::Variable if !is_statement(context, binding) => return,
        _ if is_import(context, binding) => "Import",
        _ => "Variable",
    };

    let text = context.name(name);

    if !context.is_ignored(&text) {
        context.report(
            Rule::UnusedVariable,
            name,
            format!("{category} `{text}` is never used."),
        );
    }
}

pub(crate) fn is_import(context: &Context<'_>, binding: &Binding) -> bool {
    binding.value.is_some_and(
        |value| matches!(context.kind(value), NodeKind::Call { callee, .. } if context.global(callee) == Some(b"require")),
    )
}

pub(crate) fn is_statement(context: &Context<'_>, binding: &Binding) -> bool {
    match binding.kind {
        BindingKind::Function | BindingKind::Class => true,

        BindingKind::Variable => !matches!(
            context.preceding(binding.declaration),
            Some(TokenKind::Keyword(
                Keyword::If | Keyword::ElseIf | Keyword::While
            ))
        ),

        _ => false,
    }
}

fn receiver(context: &mut Context<'_>, index: BindingIndex, binding: &Binding) {
    let NodeKind::Function {
        keyword: Some(keyword),
        ..
    } = context.kind(binding.declaration)
    else {
        return;
    };

    if binding.shadows.is_none()
        && context.usage(index).is_used()
        && !context.symbols.has_value(b"self")
        && context.uses_global(b"self")
    {
        let start = context.file.node(binding.declaration).start;
        let end = context.file.range(context.tree.token(keyword).span()).end;

        context.report_range(
            Rule::LocalShadow,
            binding.declaration,
            start..end,
            "`self` hides a global that this file uses.",
        );
    }
}

fn shadowing(context: &mut Context<'_>, index: BindingIndex, binding: &Binding, name: NodeIndex) {
    let text = context.name(name);
    let usage = context.usage(index);

    let Some(outer) = binding.shadows else {
        if usage.is_used()
            && !context.symbols.has_value(context.text(name))
            && context.uses_global(context.text(name))
        {
            context.report(
                Rule::LocalShadow,
                name,
                format!("`{text}` hides a global that this file uses."),
            );
        }

        return;
    };

    let is_outer_known = context.usage(outer).is_used();
    let outer = context.names.binding(outer);

    let is_repeated = outer.declaration == binding.declaration
        && matches!(
            (outer.kind, binding.kind),
            (BindingKind::Variable, BindingKind::Variable)
                | (
                    BindingKind::Parameter | BindingKind::Receiver,
                    BindingKind::Parameter
                )
        );

    if is_repeated && text != "_" {
        return context.report(
            Rule::DuplicateLocal,
            name,
            if outer.kind == BindingKind::Receiver {
                "The colon in this function's name already declares `self`.".into()
            } else {
                format!("`{text}` is already declared here.")
            },
        );
    }

    let is_in_function =
        context.names.scope(outer.scope).function == context.names.scope(binding.scope).function;

    let is_redefinition =
        outer.kind == BindingKind::Function && binding.kind == BindingKind::Function;

    if is_in_function
        && !is_redefinition
        && !is_repeated
        && (is_statement(context, outer)
            || is_statement(context, binding)
            || !(is_outer_known || outer.kind == BindingKind::Parameter))
        && usage.is_used()
    {
        context.report(
            Rule::LocalShadow,
            name,
            format!("`{text}` hides an earlier local."),
        );
    }
}

fn uninitialized(
    context: &mut Context<'_>,
    index: BindingIndex,
    binding: &Binding,
    name: NodeIndex,
) {
    if binding.value.is_some() || context.usage(index).is_written() {
        return;
    }

    if let NodeKind::Local { values, .. } | NodeKind::Constant { values, .. } =
        context.kind(binding.declaration)
        && context
            .list(values)
            .last()
            .is_some_and(|last| can_expand(context, last.node))
    {
        return;
    }

    let first = context
        .names
        .uses(Target::Binding(index))
        .iter()
        .find(|used| used.access != Access::Inspect);

    if let Some(first) = first {
        context.report(
            Rule::UninitializedLocal,
            first.node,
            format!(
                "`{}` never gets a value. Assign `nil` if that is intended.",
                context.name(name)
            ),
        );
    }
}

fn unchecked(context: &mut Context<'_>, index: BindingIndex, binding: &Binding, name: NodeIndex) {
    if !context.usage(index).is_read()
        && let Some(value) = binding.value
        && let NodeKind::Call { callee, .. } = context.kind(unwrap(context.tree, value))
        && is_protected(context, callee)
    {
        context.report(
            Rule::IgnoredPcallResult,
            name,
            "Errors in this call go unnoticed. Check whether it succeeded.",
        );
    }
}

fn constants(context: &mut Context<'_>, index: BindingIndex, binding: &Binding, name: NodeIndex) {
    if binding.is_constant || !context.is_enabled(Rule::PreferConst) {
        return;
    }

    let is_kept = |index: BindingIndex, value: Option<NodeIndex>| {
        context.usage(index).is_reassigned()
            || context.is_mutated(index)
                && value.is_some_and(|value| {
                    context.tree.node(unwrap(context.tree, value)).tag() == Tag::Table
                })
    };

    let NodeKind::Local {
        bindings, values, ..
    } = context.kind(binding.declaration)
    else {
        if matches!(binding.kind, BindingKind::Function | BindingKind::Class)
            && !is_kept(index, None)
        {
            context.report(
                Rule::PreferConst,
                name,
                format!(
                    "Nothing reassigns `{}`. Declare it with `const`.",
                    context.name(name)
                ),
            );
        }

        return;
    };

    let entries = context.list(bindings);

    let names = entries.iter().map(|entry| match context.kind(entry.node) {
        NodeKind::Binding { name, .. } => name,
        _ => entry.node,
    });

    if values.is_empty() || names.clone().next() != Some(name) {
        return;
    }

    let is_constant = names
        .clone()
        .filter_map(|name| context.binding(name))
        .all(|index| !is_kept(index, context.names.binding(index).value));

    if is_constant {
        let start = context.file.node(name).start;

        let end = names
            .clone()
            .next_back()
            .map_or(start, |name| context.file.node(name).end);

        let list: Vec<_> = names
            .map(|name| format!("`{}`", context.name(name)))
            .collect();

        context.report_range(
            Rule::PreferConst,
            name,
            start..end,
            format!(
                "Nothing reassigns {}. Declare {} with `const`.",
                list.join(", "),
                if list.len() == 1 { "it" } else { "them" }
            ),
        );
    }
}

impl Context<'_> {
    pub(crate) fn is_ignored(&self, name: &str) -> bool {
        self.options
            .unused
            .ignored
            .as_ref()
            .map_or_else(|| name.starts_with('_'), |ignored| ignored.is_match(name))
    }

    fn uses_global(&self, name: &[u8]) -> bool {
        self.is_enabled(Rule::LocalShadow)
            && self
                .names
                .globals()
                .any(|(_, global)| global.space == Space::Value && self.text(global.name) == name)
    }
}
