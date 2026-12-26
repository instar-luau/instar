use std::{collections::HashSet, ops::Range};

use instar_syntax::Mode;
use vermis::tree::{ListEntry, NodeIndex, NodeKind, Tag};

use super::flow;
use crate::{Rule, context::Context};

pub(crate) fn returns(context: &mut Context<'_>, node: NodeIndex) {
    if context.mode == Mode::Strict || !context.is_enabled(Rule::ImplicitReturn) {
        return;
    }

    let NodeKind::Function {
        body: Some(body), ..
    } = context.kind(node)
    else {
        return;
    };

    if !returns_value(context, body) {
        return;
    }

    let Some(statement) = flow::fallthrough(context, body) else {
        return;
    };

    let mut range = match context.kind(statement) {
        NodeKind::Block { .. } => gap(context, statement),
        _ => context.file.node(statement),
    };

    let has_end = !matches!(
        context.tree.node(statement).tag(),
        Tag::CallStatement | Tag::Assignment | Tag::Local | Tag::Constant
    );

    if has_end && context.file.text()[range.clone()].contains('\n') {
        let line = context.file.text()[..range.end]
            .rfind('\n')
            .map_or(0, |end| end + 1);

        range.start = line.max(range.end - "end".len());
    }

    context.report_range(
        Rule::ImplicitReturn,
        node,
        range,
        "The function can end here without returning a value, but returns one elsewhere.",
    );
}

fn gap(context: &Context<'_>, block: NodeIndex) -> Range<usize> {
    let next = context.tree.node(block).tokens().end.get();
    let span = |position: usize| context.file.range(context.tree.tokens[position].span());

    span(next - 1).end..span(next).start
}

fn returns_value(context: &Context<'_>, node: NodeIndex) -> bool {
    match context.kind(node) {
        NodeKind::Return { values, .. } => !values.is_empty(),

        NodeKind::Block { .. }
        | NodeKind::If { .. }
        | NodeKind::Branch { .. }
        | NodeKind::Else { .. }
        | NodeKind::While { .. }
        | NodeKind::Repeat { .. }
        | NodeKind::NumericFor { .. }
        | NodeKind::GenericFor { .. }
        | NodeKind::Do { .. } => context
            .tree
            .node(node)
            .children()
            .any(|child| returns_value(context, child)),

        _ => false,
    }
}

pub(crate) fn duplicates(context: &mut Context<'_>, statements: &[ListEntry]) {
    if !context.is_enabled(Rule::DuplicateFunction) {
        return;
    }

    let mut paths = HashSet::new();

    for statement in statements {
        if let Some((name, path)) = path(context, statement.node)
            && !paths.insert(path)
        {
            context.report(
                Rule::DuplicateFunction,
                name,
                format!("`{}` is already defined in this block.", context.name(name)),
            );
        }
    }
}

fn path<'file>(
    context: &Context<'file>,
    statement: NodeIndex,
) -> Option<(NodeIndex, Vec<&'file [u8]>)> {
    let function = match context.kind(statement) {
        NodeKind::Export { declaration, .. } => declaration,
        _ => statement,
    };

    let NodeKind::Function {
        name: Some(name),
        prefix,
        ..
    } = context.kind(function)
    else {
        return None;
    };

    let prefix = prefix.map(|prefix| context.tree.token(prefix).bytes(context.tree.source));

    if matches!(prefix, Some(b"declare" | b"type")) {
        return None;
    }

    let path = match context.kind(name) {
        NodeKind::FunctionName { path, method, .. } => context
            .list(path)
            .iter()
            .map(|entry| entry.node)
            .chain(method)
            .map(|part| context.text(part))
            .collect(),

        _ => vec![context.text(name)],
    };

    Some((name, path))
}
