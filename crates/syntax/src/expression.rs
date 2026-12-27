use std::str;

use vermis::{
    token::{Keyword, Symbol, TokenKind},
    tree::{NodeIndex, NodeKind, Tree},
};

use crate::{File, Target};

/// Returns the expression inside any parentheses, type assertions, and instantiations.
#[must_use]
pub fn unwrap(tree: &Tree<'_>, mut node: NodeIndex) -> NodeIndex {
    while let NodeKind::Group { expression, .. }
    | NodeKind::Assertion { expression, .. }
    | NodeKind::Instantiate { expression, .. } = tree.node(node).kind()
    {
        node = expression;
    }

    node
}

pub(crate) fn is_closure(tree: &Tree<'_>, node: NodeIndex) -> bool {
    matches!(
        tree.node(unwrap(tree, node)).kind(),
        NodeKind::Function { .. }
    )
}

/// Returns whether a node calls the global `require`.
///
/// Like Luau, this does not count calls with parentheses around `require`.
#[must_use]
pub fn is_require(file: &File, node: NodeIndex) -> bool {
    calls_require(file.tree(), node, |callee| file.names().target(callee))
}

pub(crate) fn calls_require(
    tree: &Tree<'_>,
    node: NodeIndex,
    target: impl FnOnce(NodeIndex) -> Option<Target>,
) -> bool {
    matches!(
        tree.node(node).kind(),
        NodeKind::Call { callee, .. }
            if tree.text(callee) == b"require" && matches!(target(callee), Some(Target::Global(_)))
    )
}

/// Returns the value of a number node.
#[must_use]
pub fn number(tree: &Tree<'_>, node: NodeIndex) -> Option<f64> {
    let NodeKind::Number { token } = tree.node(node).kind() else {
        return None;
    };

    let bytes = tree.token(token).bytes(tree.source);
    let digits: Vec<_> = bytes.iter().copied().filter(|byte| *byte != b'_').collect();

    match digits.as_slice() {
        [b'0', b'x' | b'X', digits @ ..] => integer(digits, 16),
        [b'0', b'b' | b'B', digits @ ..] => integer(digits, 2),
        digits => str::from_utf8(digits).ok()?.parse().ok(),
    }
}

fn integer(digits: &[u8], radix: u32) -> Option<f64> {
    digits.iter().try_fold(0.0, |value, digit| {
        let digit = char::from(*digit).to_digit(radix)?;

        Some(value * f64::from(radix) + f64::from(digit))
    })
}

/// Computes arithmetic on number literals.
#[must_use]
pub fn arithmetic(tree: &Tree<'_>, node: NodeIndex) -> Option<f64> {
    match tree.node(unwrap(tree, node)).kind() {
        NodeKind::Unary { operator, operand }
            if tree.token(operator).kind == TokenKind::Symbol(Symbol::Subtract) =>
        {
            Some(-arithmetic(tree, operand)?)
        }

        NodeKind::Binary {
            left,
            operator,
            right,
        } => {
            let left = arithmetic(tree, left)?;
            let right = arithmetic(tree, right)?;

            match tree.token(operator).kind {
                TokenKind::Symbol(Symbol::Add) => Some(left + right),
                TokenKind::Symbol(Symbol::Subtract) => Some(left - right),
                TokenKind::Symbol(Symbol::Multiply) => Some(left * right),
                TokenKind::Symbol(Symbol::Divide) => Some(left / right),
                TokenKind::Symbol(Symbol::FloorDivide) => Some((left / right).floor()),
                TokenKind::Symbol(Symbol::Modulo) => Some(left - right * (left / right).floor()),
                TokenKind::Symbol(Symbol::Power) => Some(left.powf(right)),
                _ => None,
            }
        }

        _ => number(tree, unwrap(tree, node)),
    }
}

/// Returns whether a constant expression counts as true in a condition.
#[must_use]
pub fn truth(tree: &Tree<'_>, node: NodeIndex) -> Option<bool> {
    let node = unwrap(tree, node);

    match tree.node(node).kind() {
        NodeKind::Nil { .. } => Some(false),

        NodeKind::Boolean { token } => {
            Some(tree.token(token).kind == TokenKind::Keyword(Keyword::True))
        }

        NodeKind::String { .. } | NodeKind::Table { .. } | NodeKind::Function { .. } => Some(true),

        NodeKind::Unary { operator, operand }
            if tree.token(operator).kind == TokenKind::Keyword(Keyword::Not) =>
        {
            Some(!truth(tree, operand)?)
        }

        NodeKind::Binary {
            left,
            operator,
            right,
        } => {
            let operands = || arithmetic(tree, left).zip(arithmetic(tree, right));

            #[expect(clippy::float_cmp, reason = "Luau compares numbers exactly")]
            match tree.token(operator).kind {
                TokenKind::Symbol(Symbol::Equal) => operands().map(|(left, right)| left == right),

                TokenKind::Symbol(Symbol::NotEqual) => {
                    operands().map(|(left, right)| left != right)
                }

                TokenKind::Symbol(Symbol::LessThan) => operands().map(|(left, right)| left < right),

                TokenKind::Symbol(Symbol::LessThanOrEqual) => {
                    operands().map(|(left, right)| left <= right)
                }

                TokenKind::Symbol(Symbol::GreaterThan) => {
                    operands().map(|(left, right)| left > right)
                }

                TokenKind::Symbol(Symbol::GreaterThanOrEqual) => {
                    operands().map(|(left, right)| left >= right)
                }

                _ => arithmetic(tree, node).map(|_| true),
            }
        }

        _ => arithmetic(tree, node).map(|_| true),
    }
}
