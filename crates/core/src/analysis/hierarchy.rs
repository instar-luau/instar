use std::ops::Range;

use vermis::tree::{NodeIndex, NodeKind, Tree};

use crate::syntax::expression::unwrap;

pub(super) fn calls(tree: &Tree<'_>, prefix: usize) -> Vec<Range<usize>> {
    tree.nodes
        .iter()
        .filter_map(|node| match node.kind {
            NodeKind::Call { callee, .. } => match tree.node(unwrap(tree, callee)).kind {
                NodeKind::Name { .. } => Some(unwrap(tree, callee)),
                NodeKind::Field { name, .. } => Some(name),
                _ => None,
            },

            NodeKind::MethodCall { method, .. } => Some(method),
            _ => None,
        })
        .map(|name| shift(tree, name, prefix))
        .collect()
}

pub(super) fn superclasses(tree: &Tree<'_>, prefix: usize) -> Vec<(Range<usize>, Range<usize>)> {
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

            Some((shift(tree, name, prefix), shift(tree, superclass, prefix)))
        })
        .collect()
}

fn shift(tree: &Tree<'_>, node: NodeIndex, prefix: usize) -> Range<usize> {
    let span = tree.node(node).span;

    span.start + prefix..span.end + prefix
}
