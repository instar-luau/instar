use std::ops::Range;

use vermis::{
    token::{Keyword, TokenKind},
    tree::{NodeIndex, NodeKind, Tag, Tree},
};

use crate::{Edit, File};

pub(super) fn around(file: &File, range: &Range<usize>) -> Vec<NodeIndex> {
    let tree = file.tree();
    let mut nodes = vec![tree.root()];
    let mut last = tree.root();

    while let Some(child) = tree.node(last).children().find(|child| {
        let node = file.node(*child);

        !node.is_empty() && node.start <= range.start && range.end <= node.end
    }) {
        nodes.push(child);
        last = child;
    }

    nodes
}

pub(super) fn statement(tree: &Tree<'_>, nodes: &[NodeIndex]) -> Option<usize> {
    nodes
        .windows(2)
        .rposition(|pair| tree.node(pair[0]).tag() == Tag::Block)
        .map(|position| position + 1)
}

pub(super) fn is_immediate(tree: &Tree<'_>, nodes: &[NodeIndex]) -> bool {
    nodes.windows(2).all(|pair| {
        let child = pair[1];

        match tree.node(pair[0]).kind() {
            NodeKind::Function { .. }
            | NodeKind::Class { .. }
            | NodeKind::While { .. }
            | NodeKind::Repeat { .. } => false,

            NodeKind::If { branches, .. } => tree
                .list(branches)
                .first()
                .is_some_and(|branch| branch.node == child),

            NodeKind::Binary {
                operator, right, ..
            } => {
                right != child
                    || !matches!(
                        tree.token(operator).kind,
                        TokenKind::Keyword(Keyword::And | Keyword::Or)
                    )
            }

            NodeKind::Conditional { condition, .. } => condition == child,
            _ => true,
        }
    })
}

pub(super) fn is_last_value(tree: &Tree<'_>, parent: NodeIndex, node: NodeIndex) -> bool {
    let (NodeKind::Arguments { values, .. }
    | NodeKind::Return { values, .. }
    | NodeKind::Local { values, .. }
    | NodeKind::Constant { values, .. }
    | NodeKind::Assignment { values, .. }
    | NodeKind::GenericFor { values, .. }) = tree.node(parent).kind()
    else {
        return false;
    };

    tree.list(values)
        .last()
        .is_some_and(|entry| entry.node == node)
}

pub(super) fn checked(file: &File, edits: Vec<Edit>) -> Option<Vec<Edit>> {
    let changed = File::new(Edit::apply(file.text(), edits.clone()));

    (changed.errors().len() == 0).then_some(edits)
}
