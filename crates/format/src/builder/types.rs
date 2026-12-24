use vermis::{
    token::{Symbol, TokenKind},
    tree::{NodeIndex, NodeKind},
};

use super::cursor::{Builder, Gap, Place};
use crate::document::{Layout, Nesting};

impl Builder<'_> {
    pub(crate) fn typed(&mut self, annotation: Option<NodeIndex>) {
        if let Some(annotation) = annotation {
            self.token();
            self.space();
            self.node(annotation);
        }
    }

    pub(crate) fn union(&mut self, index: NodeIndex) {
        let start = self.operands.len();
        self.flatten_types(index);
        let end = self.operands.len();

        self.hug(|builder| {
            if builder.has_leading_operator(index) {
                builder.token();
                builder.space();
            }

            builder.node(builder.operands[start]);

            builder.indent(Nesting::Continuation, |builder| {
                builder.alternatives(start + 1, end)
            })
        });

        self.operands.truncate(start);
    }

    fn alternatives(&mut self, start: usize, end: usize) -> bool {
        let mut is_broken = false;

        for position in start..end {
            is_broken |= self.gap(Gap::Soft(Place::Between, true));
            self.token();
            is_broken |= self.space();
            self.node(self.operands[position]);
        }

        is_broken
    }

    fn has_leading_operator(&self, mut index: NodeIndex) -> bool {
        loop {
            match self.tree.node(index).kind() {
                NodeKind::TypeUnion { left, .. } | NodeKind::TypeIntersection { left, .. } => {
                    let Some(left) = left else {
                        return true;
                    };

                    index = left;
                }

                _ => return false,
            }
        }
    }

    fn flatten_types(&mut self, index: NodeIndex) {
        let mut pending = vec![index];

        while let Some(node) = pending.pop() {
            match self.tree.node(node).kind() {
                NodeKind::TypeUnion { left, right, .. }
                | NodeKind::TypeIntersection { left, right, .. } => {
                    pending.push(right);
                    pending.extend(left);
                }

                _ => self.operands.push(node),
            }
        }
    }

    pub(crate) fn generic(&mut self, default: Option<NodeIndex>) {
        self.token();

        if self.current().kind == TokenKind::Symbol(Symbol::Ellipsis) {
            self.token();
        }

        if let Some(default) = default {
            self.space();
            self.typed(Some(default));
        }
    }

    pub(crate) fn property(
        &mut self,
        has_access: bool,
        is_index: bool,
        key: NodeIndex,
        annotation: NodeIndex,
    ) {
        if has_access {
            self.token();
            self.space();
        }

        if is_index {
            self.delimited(key);
        } else {
            self.node(key);
        }

        self.typed(Some(annotation));
    }

    pub(crate) fn signature(
        &mut self,
        attributes: Option<NodeIndex>,
        generics: Option<NodeIndex>,
        parameters: NodeIndex,
        returns: NodeIndex,
    ) {
        if let Some(attributes) = attributes {
            self.attributes(attributes, true);
        }

        if let Some(generics) = generics {
            self.node(generics);
        }

        self.node(parameters);
        self.space();
        self.token();
        self.space();
        self.group(Layout::Return, |builder| builder.node(returns));
    }
}
