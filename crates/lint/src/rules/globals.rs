use instar_syntax::{Access, Mode, ScopeIndex, Space, Target, Use};

use vermis::{
    token::{Keyword, TokenKind},
    tree::{NodeIndex, Tag},
};

use crate::{Rule, context::Context};

pub(crate) fn check(context: &mut Context<'_>) {
    let is_unchecked = context.mode == Mode::NoCheck;

    for (index, global) in context.names.globals() {
        if global.space != Space::Value {
            continue;
        }

        let text = context.text(global.name);
        let name = context.name(global.name);
        let uses = context.names.uses(Target::Global(index));
        let is_declared = context.is_declared(index);
        let is_known = is_declared || context.symbols.has_value(text);

        let is_assigned = uses.iter().any(|used| used.access == Access::Write);

        for used in uses {
            if context.is_enabled(Rule::GlobalUsage) {
                context.report(
                    Rule::GlobalUsage,
                    used.node,
                    format!("`{name}` is a global."),
                );
            }

            if let Some(reason) = context.options.restricted_globals.get(&*name) {
                context.report(
                    Rule::RestrictedGlobals,
                    used.node,
                    format!("`{name}` is restricted. {reason}"),
                );
            }

            check_use(context, used, &name, is_known, is_assigned, is_unchecked);
        }

        if !is_known && is_assigned && text != b"_" && is_confined(context, uses) {
            context.report(
                Rule::GlobalUsedAsLocal,
                uses[0].node,
                format!("Only one function uses `{name}`. Declare it with `local`."),
            );
        }

        if context.options.unused.global_functions
            && !context.is_ignored(&name)
            && let Some(definition) = unused_definition(context, uses)
        {
            context.report(
                Rule::UnusedVariable,
                definition,
                format!("Function `{name}` is never used."),
            );
        }
    }
}

fn check_use(
    context: &mut Context<'_>,
    used: &Use,
    name: &str,
    is_known: bool,
    is_assigned: bool,
    is_unchecked: bool,
) {
    let is_type_function = context.names.scope(used.scope).is_type_function;

    match used.access {
        _ if name == "_" && is_placeholder_read(context, used) => context.report(
            Rule::PlaceholderRead,
            used.node,
            "`_` marks values to ignore. Give this one a name.",
        ),

        Access::Read | Access::Update
            if is_unchecked && !is_known && !is_assigned && !is_type_function =>
        {
            context.report(
                Rule::UnknownGlobal,
                used.node,
                format!("Nothing defines `{name}`."),
            );
        }

        _ => {}
    }

    if !matches!(used.access, Access::Write | Access::Update) || context.is_declaration(used.node) {
        return;
    }

    if !is_known {
        context.report(
            Rule::UnscopedVariables,
            used.node,
            format!("This creates the global `{name}`. Declare it with `local`."),
        );
    } else if used.access == Access::Write {
        context.report(
            Rule::BuiltinGlobalWrite,
            used.node,
            format!("This replaces the built-in `{name}`."),
        );
    }
}

fn is_confined(context: &Context<'_>, uses: &[Use]) -> bool {
    if !context.is_enabled(Rule::GlobalUsedAsLocal) {
        return false;
    }

    let root = context.tree.root();
    let outer = outermost(context, uses[0].scope);

    if outer != root
        && uses
            .iter()
            .all(|used| outermost(context, used.scope) == outer)
    {
        return true;
    }

    let mut writers = Vec::new();

    for used in uses {
        let function = context.names.scope(used.scope).function;

        if used.access == Access::Write {
            if function == root {
                return false;
            }

            if is_definition(context, used.node) {
                if !writers.contains(&function) {
                    return false;
                }
            } else if !is_conditional(context, used.scope) {
                writers.push(function);
            }
        } else if used.access != Access::Inspect && function != root && !writers.contains(&function)
        {
            return false;
        }
    }

    true
}

fn outermost(context: &Context<'_>, scope: ScopeIndex) -> NodeIndex {
    let mut scope = context.names.scope(scope);
    let mut outer = scope.function;

    while let Some(parent) = scope.parent {
        scope = context.names.scope(parent);

        if scope.function != context.tree.root() {
            outer = scope.function;
        }
    }

    outer
}

fn is_conditional(context: &Context<'_>, scope: ScopeIndex) -> bool {
    let mut scope = context.names.scope(scope);
    let function = scope.function;

    while scope.function == function {
        let node = context.tree.node(scope.node);

        let is_conditional = match node.tag() {
            Tag::Branch | Tag::While | Tag::NumericFor | Tag::GenericFor | Tag::Conditional => true,

            Tag::Block => matches!(
                context.preceding(scope.node),
                Some(TokenKind::Keyword(Keyword::Else | Keyword::Repeat))
            ),

            _ => false,
        };

        if is_conditional {
            return true;
        }

        let Some(parent) = scope.parent else {
            break;
        };

        scope = context.names.scope(parent);
    }

    false
}

fn is_definition(context: &Context<'_>, name: NodeIndex) -> bool {
    context.preceding(name) == Some(TokenKind::Keyword(Keyword::Function))
        && !context.is_ambient(name)
}

fn unused_definition(context: &Context<'_>, uses: &[Use]) -> Option<NodeIndex> {
    let is_unused = uses
        .iter()
        .all(|used| used.access == Access::Write && is_definition(context, used.node));

    is_unused.then(|| uses.last().map(|used| used.node))?
}

pub(crate) fn is_placeholder_read(context: &Context<'_>, used: &Use) -> bool {
    match used.access {
        Access::Read | Access::Update => true,
        Access::Write => is_definition(context, used.node),
        Access::Inspect => false,
    }
}
