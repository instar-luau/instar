use std::ops::Range;

use vermis::tree::{NodeIndex, NodeKind, Tree};

use crate::{analysis::source::parse, syntax::expression::unwrap};

/// Returns the name ranges of called functions and methods, in source order.
#[must_use]
pub fn calls(source: &str) -> Vec<Range<usize>> {
    let (tree, prefix) = parse(source);

    tree.nodes
        .iter()
        .filter_map(|node| match node.kind {
            NodeKind::Call { callee, .. } => match tree.node(unwrap(&tree, callee)).kind {
                NodeKind::Name { .. } => Some(unwrap(&tree, callee)),
                NodeKind::Field { name, .. } => Some(name),
                _ => None,
            },

            NodeKind::MethodCall { method, .. } => Some(method),
            _ => None,
        })
        .map(|name| shift(&tree, name, prefix))
        .collect()
}

/// Returns each class name range with the name range of its superclass.
#[must_use]
pub fn superclasses(source: &str) -> Vec<(Range<usize>, Range<usize>)> {
    let (tree, prefix) = parse(source);

    tree.nodes
        .iter()
        .filter_map(|node| {
            let NodeKind::Class {
                name,
                extends: Some(extends),
                ..
            } = node.kind
            else {
                return None;
            };

            let NodeKind::Extends { superclass, .. } = tree.node(extends).kind else {
                return None;
            };

            let superclass = match tree.node(superclass).kind {
                NodeKind::Field { name, .. } => name,
                _ => superclass,
            };

            Some((shift(&tree, name, prefix), shift(&tree, superclass, prefix)))
        })
        .collect()
}

fn shift(tree: &Tree<'_>, node: NodeIndex, prefix: usize) -> Range<usize> {
    let span = tree.node(node).span;

    span.start + prefix..span.end + prefix
}
