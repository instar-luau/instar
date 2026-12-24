use vermis::tree::{ListEntry, NodeIndex, NodeKind, Tag};

use crate::{Rule, context::Context};

pub(crate) fn same_line(context: &mut Context<'_>, statements: &[ListEntry]) {
    if !context.is_enabled(Rule::SameLineStatement) {
        return;
    }

    let source = context.tree.source;
    let mut has_reported = false;

    for pair in statements.windows(2) {
        let end = context.tree.node(pair[0].node).span().end;

        if source[end..start(context, pair[1].node)].contains(&b'\n') {
            has_reported = false;

            continue;
        }

        let declared = match context.kind(pair[0].node) {
            NodeKind::Export { declaration, .. } => declaration,
            _ => pair[0].node,
        };

        let is_scoped = matches!(
            context.tree.node(declared).tag(),
            Tag::Local | Tag::Constant
        ) && context.tree.node(pair[1].node).tag() == Tag::Do;

        if !has_reported && pair[0].separator.is_none() && !is_scoped {
            context.report(
                Rule::SameLineStatement,
                pair[1].node,
                "Start this statement on a new line, or end the previous one with `;`.",
            );

            has_reported = true;
        }
    }
}

fn start(context: &Context<'_>, statement: NodeIndex) -> usize {
    let token = match context.kind(statement) {
        NodeKind::Function {
            attributes: Some(_),
            prefix,
            keyword,
            ..
        } => prefix.or(keyword),

        NodeKind::Export { keyword, .. } => Some(keyword),
        _ => None,
    };

    token.map_or_else(
        || context.tree.node(statement).span().start,
        |token| context.tree.token(token).span().start,
    )
}

struct Line {
    offset: usize,

    column: usize,
}

pub(crate) fn continuations(context: &mut Context<'_>, statements: &[ListEntry]) {
    if !context.is_enabled(Rule::MultiLineStatement) {
        return;
    }

    for statement in statements {
        let offset = start(context, statement.node);
        let end = context.tree.node(statement.node).span().end;

        if !context.tree.source[offset..end].contains(&b'\n') {
            continue;
        }

        let mut line = Line {
            offset,
            column: column(context, offset),
        };

        if let Some(node) = unindented(context, &mut line, statement.node) {
            context.report(
                Rule::MultiLineStatement,
                node,
                "Indent this line to show that it continues the statement above.",
            );
        }
    }
}

fn column(context: &Context<'_>, offset: usize) -> usize {
    context.tree.source[..offset]
        .iter()
        .rev()
        .take_while(|byte| **byte != b'\n')
        .count()
}

fn unindented(context: &Context<'_>, line: &mut Line, node: NodeIndex) -> Option<NodeIndex> {
    let syntax = context.tree.node(node);

    let children = match syntax.kind() {
        NodeKind::Block { .. }
        | NodeKind::Table { .. }
        | NodeKind::Repeat { .. }
        | NodeKind::Class { .. }
        | NodeKind::TypeAlias { .. }
        | NodeKind::Declaration { .. }
        | NodeKind::Binding { .. }
        | NodeKind::InstantiationArguments { .. } => return None,

        NodeKind::Export { declaration, .. } => return unindented(context, line, declaration),

        NodeKind::Function { name, .. } => {
            return match name {
                Some(name) if context.tree.node(name).tag() == Tag::FunctionName => {
                    starts_line(context, line, name).then_some(name)
                }

                Some(_) => None,
                None => starts_line(context, line, node).then_some(node),
            };
        }

        NodeKind::Field { receiver, .. } => [Some(receiver), None],

        NodeKind::MethodCall {
            receiver,
            arguments,
            ..
        } => [Some(receiver), Some(arguments)],

        NodeKind::Assertion { expression, .. } => [Some(expression), None],
        _ => [None, None],
    };

    let is_expression = matches!(
        syntax.tag(),
        Tag::Name
            | Tag::Number
            | Tag::String
            | Tag::Boolean
            | Tag::Nil
            | Tag::Variadic
            | Tag::Unary
            | Tag::Binary
            | Tag::Group
            | Tag::Call
            | Tag::MethodCall
            | Tag::Field
            | Tag::Index
            | Tag::Instantiate
            | Tag::Assertion
            | Tag::Conditional
            | Tag::Interpolation
    );

    if is_expression && starts_line(context, line, node) {
        return Some(node);
    }

    if children[0].is_some() {
        return children
            .into_iter()
            .flatten()
            .find_map(|child| unindented(context, line, child));
    }

    let is_interpolation = syntax.tag() == Tag::Interpolation;

    syntax
        .children()
        .filter(|child| !(is_interpolation && context.tree.node(*child).tag() == Tag::String))
        .find_map(|child| unindented(context, line, child))
}

fn starts_line(context: &Context<'_>, line: &mut Line, node: NodeIndex) -> bool {
    let start = context.tree.node(node).span().start;

    if start <= line.offset || !context.tree.source[line.offset..start].contains(&b'\n') {
        return false;
    }

    line.offset = start;

    column(context, start) <= line.column
}
