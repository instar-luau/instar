use vermis::{
    token::TokenKind,
    tree::{NodeIndex, NodeKind},
};

use crate::lint::{catalog::RULES, context::Context, directives};

struct Statement {
    column: usize,
    line: usize,
}

pub(super) fn line(context: &Context<'_, '_>, offset: usize) -> usize {
    context
        .lines()
        .partition_point(|start| *start <= offset)
        .saturating_sub(1)
}

fn start(context: &Context<'_, '_>, statement: NodeIndex) -> usize {
    let tree = context.tree;

    match tree.node(statement).kind {
        NodeKind::Function {
            attributes: Some(_),
            prefix,
            keyword,
            ..
        } => prefix
            .or(keyword)
            .map_or(tree.node(statement).span.start, |token| {
                tree.token(token).span.start
            }),

        NodeKind::Export {
            attributes: Some(_),
            keyword,
            ..
        }
        | NodeKind::Declaration { keyword, .. } => tree.token(keyword).span.start,

        _ => tree.node(statement).span.start,
    }
}

pub(super) fn same_line(context: &mut Context<'_, '_>) {
    let tree = context.tree;
    let mut reported = None;
    let mut pending = vec![tree.root];

    while let Some(node) = pending.pop() {
        if let NodeKind::Block { statements } = &tree.node(node).kind {
            for pair in tree.list(statements).windows(2) {
                let [previous, current] = pair else {
                    continue;
                };

                let current_line = line(context, start(context, current.node));

                let declaration = |node| match tree.node(node).kind {
                    NodeKind::Export { declaration, .. } => declaration,
                    _ => node,
                };

                if current_line == line(context, tree.node(previous.node).span.end)
                    && reported != Some(current_line)
                    && previous.separator.is_none()
                    && !(matches!(
                        tree.node(declaration(previous.node)).kind,
                        NodeKind::Local { .. } | NodeKind::Constant { .. }
                    ) && matches!(tree.node(current.node).kind, NodeKind::Do { .. }))
                {
                    context.emit(
                        current.node,
                        "SameLineStatement",
                        "A new statement starts on the same line; add a semicolon to separate the statements.",
                    );

                    reported = Some(current_line);
                }
            }
        }

        pending.extend(tree.children(node).into_iter().rev());
    }
}

pub(super) fn check(context: &mut Context<'_, '_>, statement: NodeIndex) {
    let tree = context.tree;
    let offset = start(context, statement);
    let line = line(context, offset);

    let mut layout = Statement {
        column: offset - context.lines()[line],
        line,
    };

    if let NodeKind::Function {
        prefix: None,
        name: Some(name),
        ..
    } = tree.node(statement).kind
        && expression(
            context,
            &mut layout,
            tree.node(name).span.start,
            tree.node(name).span.end,
        )
    {
        return;
    }

    visit(context, &mut layout, statement);
}

fn visit(context: &mut Context<'_, '_>, layout: &mut Statement, node: NodeIndex) -> bool {
    let tree = context.tree;
    let span = tree.node(node).span;
    let kind = &tree.node(node).kind;

    if matches!(
        kind,
        NodeKind::Unary { .. }
            | NodeKind::Binary { .. }
            | NodeKind::Group { .. }
            | NodeKind::Call { .. }
            | NodeKind::MethodCall { .. }
            | NodeKind::Field { .. }
            | NodeKind::Index { .. }
            | NodeKind::Instantiate { .. }
            | NodeKind::Assertion { .. }
            | NodeKind::Conditional { .. }
            | NodeKind::Interpolation { .. }
    ) && expression(context, layout, span.start, span.end)
    {
        return true;
    }

    let children = match kind {
        NodeKind::Name { .. }
        | NodeKind::Number { .. }
        | NodeKind::String { .. }
        | NodeKind::Boolean { .. }
        | NodeKind::Nil { .. }
        | NodeKind::Variadic { .. } => {
            return expression(context, layout, span.start, span.end);
        }

        NodeKind::Function {
            attributes,
            keyword,
            ..
        } => {
            let start = match (attributes, keyword) {
                (Some(attributes), _) => tree.node(*attributes).span.start,
                (None, Some(keyword)) => tree.token(*keyword).span.start,
                (None, None) => span.start,
            };

            return expression(context, layout, start, span.end);
        }

        NodeKind::Field { receiver, .. } => vec![*receiver],

        NodeKind::MethodCall {
            receiver,
            arguments,
            ..
        } => vec![*receiver, *arguments],

        NodeKind::Interpolation { segments } => tree
            .list(segments)
            .iter()
            .map(|segment| segment.node)
            .filter(|segment| !matches!(tree.node(*segment).kind, NodeKind::String { .. }))
            .collect(),

        NodeKind::Class {
            prefix,
            name,
            extends,
            members,
            ..
        } => {
            let is_exported = context.bindings().parents[node.get()]
                .is_some_and(|parent| matches!(tree.node(parent).kind, NodeKind::Export { .. }));

            prefix
                .is_none()
                .then_some(*name)
                .filter(|_| !is_exported)
                .into_iter()
                .chain(*extends)
                .chain(
                    tree.list(members)
                        .iter()
                        .map(|member| member.node)
                        .filter(|member| {
                            matches!(tree.node(*member).kind, NodeKind::Function { .. })
                        }),
                )
                .collect()
        }

        NodeKind::Block { .. }
        | NodeKind::Table { .. }
        | NodeKind::Repeat { .. }
        | NodeKind::TypeAlias { .. }
        | NodeKind::Declaration { .. }
        | NodeKind::Attributes { .. }
        | NodeKind::Generics { .. }
        | NodeKind::Generic { .. }
        | NodeKind::Parameters { .. }
        | NodeKind::Returns { .. }
        | NodeKind::Binding { .. }
        | NodeKind::Property { .. }
        | NodeKind::InstantiationArguments { .. }
        | NodeKind::TypeName { .. }
        | NodeKind::TypeTable { .. }
        | NodeKind::TypeField { .. }
        | NodeKind::TypeIndexer { .. }
        | NodeKind::TypeFunction { .. }
        | NodeKind::TypeGroup { .. }
        | NodeKind::TypePack { .. }
        | NodeKind::GenericPack { .. }
        | NodeKind::VariadicType { .. }
        | NodeKind::TypeParameter { .. }
        | NodeKind::TypeArguments { .. }
        | NodeKind::TypeUnion { .. }
        | NodeKind::TypeIntersection { .. }
        | NodeKind::TypeOptional { .. }
        | NodeKind::TypeOf { .. } => return false,

        _ => tree.children(node),
    };

    children
        .into_iter()
        .any(|child| visit(context, layout, child))
}

fn expression(
    context: &mut Context<'_, '_>,
    layout: &mut Statement,
    start: usize,
    end: usize,
) -> bool {
    let line = line(context, start);

    if line <= layout.line {
        return false;
    }

    layout.line = line;

    if start - context.lines()[line] > layout.column {
        return false;
    }

    context.emit_range(
        start..end,
        "MultiLineStatement",
        "Statement continuation is not indented beyond the statement's starting column.",
        Vec::new(),
    );

    true
}

pub(super) fn comments(context: &mut Context<'_, '_>) {
    let mut is_leading = true;
    let mut has_mode_directive = false;
    let mut has_native_attribute = false;

    for token in &context.tree.tokens {
        if matches!(token.kind, TokenKind::Whitespace | TokenKind::EndOfFile) {
            continue;
        }

        if !matches!(token.kind, TokenKind::Comment | TokenKind::BlockComment) {
            is_leading = false;
            continue;
        }

        let Some(directive) = token.bytes(context.tree.source).strip_prefix(b"--!") else {
            continue;
        };

        if directive.is_empty() || directive.first().is_some_and(u8::is_ascii_whitespace) {
            continue;
        }

        let directive = String::from_utf8_lossy(directive);
        let words: Vec<_> = directive.split_whitespace().collect();

        let message = if is_leading {
            match words.as_slice() {
                ["nolint", ..]
                    if directives::rule_names(
                        directive.strip_prefix("nolint").unwrap_or_default(),
                    )
                    .any(|name| !RULES.iter().any(|(rule, _)| *rule == name)) =>
                {
                    Some("The `nolint` directive names an unrecognized lint rule.")
                }

                ["nolint", ..] | ["optimize", "0" | "1" | "2"] => None,

                ["strict" | "nonstrict" | "nocheck"] => {
                    if has_mode_directive {
                        Some("Type checking mode has already been specified.")
                    } else {
                        has_mode_directive = true;

                        None
                    }
                }

                ["strict" | "nonstrict" | "nocheck", ..] => {
                    Some("Type checking directive has unexpected trailing arguments.")
                }

                ["optimize", ..] => {
                    Some("The `optimize` directive requires exactly one level: `0`, `1`, or `2`.")
                }

                ["native"] => {
                    has_native_attribute = true;

                    None
                }

                ["native", ..] => Some("The `native` directive has unexpected trailing arguments."),
                _ => Some("Comment directive is not recognized."),
            }
        } else {
            Some("Comment directive appears after the first non-comment token.")
        };

        if let Some(message) = message {
            context.emit_range(
                token.span.start..token.span.end,
                "CommentDirective",
                message,
                Vec::new(),
            );
        }
    }

    if has_native_attribute && context.is_active(&["RedundantNativeAttribute"]) {
        for index in 0..context.tree.nodes.len() {
            let node = NodeIndex::new(index);

            if let NodeKind::Attribute { name, .. } = context.tree.node(node).kind
                && matches!(context.tree.text(name), b"native" | b"@native")
            {
                context.emit(
                    node,
                    "RedundantNativeAttribute",
                    "The `@native` attribute is redundant in a module with `--!native`.",
                );
            }
        }
    }
}
