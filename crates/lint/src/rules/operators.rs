use instar_syntax::{arithmetic, string, truth, unwrap};

use vermis::{
    token::{Keyword, Symbol, TokenKind},
    tree::{NodeIndex, NodeKind, Tag},
};

use crate::{Rule, context::Context};

pub(crate) const AND: TokenKind = TokenKind::Keyword(Keyword::And);
pub(crate) const OR: TokenKind = TokenKind::Keyword(Keyword::Or);
pub(crate) const NOT: TokenKind = TokenKind::Keyword(Keyword::Not);
pub(crate) const LENGTH: TokenKind = TokenKind::Symbol(Symbol::Length);

const PRIMITIVES: &[&[u8]] = &[
    b"boolean",
    b"buffer",
    b"function",
    b"nil",
    b"number",
    b"string",
    b"table",
    b"thread",
    b"userdata",
    b"vector",
];

pub(crate) fn binary(context: &mut Context<'_>, node: NodeIndex) {
    let NodeKind::Binary {
        left,
        operator,
        right,
    } = context.kind(node)
    else {
        return;
    };

    let operator = context.token(operator);

    match operator {
        AND | OR => logic(context, node, left, operator),

        TokenKind::Symbol(Symbol::Divide | Symbol::FloorDivide | Symbol::Modulo)
            if arithmetic(context.tree, right) == Some(0.0) =>
        {
            context.report(Rule::DivideByZero, right, "This divides by zero.");
        }

        _ if is_comparison(operator) => comparison(context, node, left, operator, right),
        _ => {}
    }
}

pub(crate) fn is_comparison(operator: TokenKind) -> bool {
    is_equality(operator)
        || matches!(
            operator,
            TokenKind::Symbol(
                Symbol::LessThan
                    | Symbol::LessThanOrEqual
                    | Symbol::GreaterThan
                    | Symbol::GreaterThanOrEqual
            )
        )
}

fn is_equality(operator: TokenKind) -> bool {
    matches!(
        operator,
        TokenKind::Symbol(Symbol::Equal | Symbol::NotEqual)
    )
}

pub(crate) fn has_operator(context: &Context<'_>, node: NodeIndex, expected: TokenKind) -> bool {
    matches!(context.kind(node), NodeKind::Binary { operator, .. } | NodeKind::Unary { operator, .. }
        if context.token(operator) == expected)
}

fn logic(context: &mut Context<'_>, node: NodeIndex, left: NodeIndex, operator: TokenKind) {
    if operator == OR
        && let NodeKind::Binary {
            operator, right, ..
        } = context.kind(unwrap(context.tree, left))
        && context.token(operator) == AND
    {
        if truth(context.tree, right) != Some(false) {
            context.report(
                Rule::AndOrConditional,
                node,
                "This picks the last value if the middle one is falsy. Use an `if` expression.",
            );
        } else if context.tree.node(left).tag() == Tag::Binary
            && matches!(context.tree.node(right).tag(), Tag::Nil | Tag::Boolean)
        {
            context.report(
                Rule::MisleadingAndOr,
                node,
                "This always picks the last value because the middle one is falsy.",
            );
        }
    }
}

fn comparison(
    context: &mut Context<'_>,
    node: NodeIndex,
    left: NodeIndex,
    operator: TokenKind,
    right: NodeIndex,
) {
    if has_operator(context, left, NOT) && !has_operator(context, right, NOT) {
        context.report(
            Rule::ComparisonPrecedence,
            node,
            "`not` applies to the left side only. Add parentheses to show what you mean.",
        );
    } else if matches!(context.kind(left), NodeKind::Binary { operator, .. }
        if is_comparison(context.token(operator)))
    {
        context.report(
            Rule::ComparisonPrecedence,
            node,
            "This compares the result of the first comparison. Join them with `and` instead.",
        );
    }

    if !is_equality(operator) {
        return;
    }

    let is_nan = |node| arithmetic(context.tree, node).is_some_and(f64::is_nan);
    let is_table = |node| context.tree.node(unwrap(context.tree, node)).tag() == Tag::Table;

    if is_nan(left) || is_nan(right) {
        context.report(
            Rule::CompareNan,
            node,
            "NaN never equals anything. Use `x ~= x` to detect it.",
        );
    }

    if is_table(left) || is_table(right) {
        context.report(
            Rule::ConstantTableComparison,
            node,
            "A new table never equals another one. Use `next(t) == nil` to detect empty tables.",
        );
    }

    query(context, left, right);
    query(context, right, left);
}

fn query(context: &mut Context<'_>, call: NodeIndex, literal: NodeIndex) {
    let NodeKind::Call { callee, .. } = context.kind(call) else {
        return;
    };

    let Some(name) = string(context.tree, literal) else {
        return;
    };

    let is_known = match context.global(callee) {
        Some(b"type") => PRIMITIVES.contains(&&*name),

        Some(b"typeof") => PRIMITIVES.contains(&&*name) || context.symbols.has_type(&name),
        _ => return,
    };

    if !is_known {
        context.report(
            Rule::UnknownType,
            literal,
            format!("`{}` never returns this.", context.name(callee)),
        );
    }
}
