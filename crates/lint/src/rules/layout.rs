use std::ops::Range;

use vermis::tree::{ListEntry, NodeIndex, NodeKind, Tag};

use crate::{Rule, context::Context};

pub(crate) fn same_line(context: &mut Context<'_>) {
    if !context.is_enabled(Rule::SameLineStatement) {
        return;
    }

    let mut blocks: Vec<_> = context
        .tree
        .nodes()
        .filter(|node| {
            matches!(context.kind(*node), NodeKind::Block { statements } if statements.len() > 1)
        })
        .collect();

    blocks.sort_unstable_by_key(|block| context.tree.node(*block).tokens().start.get());

    let source = context.tree.source;
    let mut last_line = None;

    for block in blocks {
        for pair in context.statements(block).windows(2) {
            let end = context.tree.node(pair[0].node).span().end;
            let start = start(context, pair[1].node);

            if pair[0].separator.is_some() || source[end..start].contains(&b'\n') {
                continue;
            }

            let line = source[..start]
                .iter()
                .rposition(|byte| *byte == b'\n')
                .unwrap_or_default();

            let declared = match context.kind(pair[0].node) {
                NodeKind::Export { declaration, .. } => declaration,
                _ => pair[0].node,
            };

            let is_scoped = matches!(
                context.tree.node(declared).tag(),
                Tag::Local | Tag::Constant
            ) && context.tree.node(pair[1].node).tag() == Tag::Do;

            if !is_scoped && last_line != Some(line) {
                context.report(
                    Rule::SameLineStatement,
                    pair[1].node,
                    "Start this statement on a new line, or end the previous one with `;`.",
                );

                last_line = Some(line);
            }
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

        if let Some(range) = unindented(context, &mut line, statement.node) {
            context.report_range(
                Rule::MultiLineStatement,
                statement.node,
                range,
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

fn unindented(context: &Context<'_>, line: &mut Line, node: NodeIndex) -> Option<Range<usize>> {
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

        NodeKind::Function {
            attributes: None,
            prefix: Some(prefix),
            keyword: Some(keyword),
            ..
        } if context.tree.token(prefix).bytes(context.tree.source) != b"declare" => {
            let span = context.tree.token(keyword).span();

            return starts_line(context, line, span.start).then(|| context.file.range(span));
        }

        NodeKind::Function { name, .. } => {
            let node = match name {
                Some(name) if context.tree.node(name).tag() == Tag::FunctionName => name,
                Some(_) => return None,
                None => node,
            };

            return starts_line(context, line, context.tree.node(node).span().start)
                .then(|| context.file.node(node));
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

    if is_expression && starts_line(context, line, syntax.span().start) {
        return Some(context.file.node(node));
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

fn starts_line(context: &Context<'_>, line: &mut Line, start: usize) -> bool {
    if start <= line.offset || !context.tree.source[line.offset..start].contains(&b'\n') {
        return false;
    }

    line.offset = start;

    column(context, start) <= line.column
}
