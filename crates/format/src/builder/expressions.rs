use vermis::{
    token::{Keyword, Symbol, TokenKind},
    tree::{ListEntry, NodeIndex, NodeKind, Tag, Tree},
};

use super::cursor::{Builder, Gap, Place};
use crate::document::{Layout, Nesting};

impl Builder<'_> {
    pub(crate) fn unary(&mut self, operand: NodeIndex) {
        let operator = self.current().kind;
        self.token();

        if operator == TokenKind::Keyword(Keyword::Not)
            || operator == TokenKind::Symbol(Symbol::Subtract) && self.current().kind == operator
        {
            self.space();
        }

        self.node(operand);
    }

    pub(crate) fn binary(&mut self, index: NodeIndex) {
        let family = operation(self.tree, index).map(|(_, operator, _)| family(operator));
        let start = self.operands.len();

        self.flatten(index, |tree, node| {
            operation(tree, node)
                .filter(|(_, operator, _)| Some(self::family(*operator)) == family)
                .map(|(left, _, right)| (left, right))
        });

        let end = self.operands.len();

        self.hug(|builder| {
            builder.node(builder.operands[start]);

            builder.indent(Nesting::Continuation, |builder| {
                let mut is_broken = false;

                for position in start + 1..end {
                    is_broken |= builder.gap(Gap::Soft(Place::Between, true));
                    builder.token();
                    is_broken |= builder.space();
                    builder.node(builder.operands[position]);
                }

                is_broken
            })
        });

        self.operands.truncate(start);
    }

    pub(crate) fn flatten(
        &mut self,
        index: NodeIndex,
        split: impl Fn(&Tree<'_>, NodeIndex) -> Option<(NodeIndex, NodeIndex)>,
    ) {
        let mut pending = vec![index];

        while let Some(node) = pending.pop() {
            if let Some((left, right)) = split(self.tree, node) {
                pending.extend([right, left]);
            } else {
                self.operands.push(node);
            }
        }
    }

    pub(crate) fn condition(&mut self, index: NodeIndex) {
        let start = self.operands.len();

        self.flatten(index, |tree, node| {
            operation(tree, node)
                .filter(|(_, operator, _)| {
                    matches!(operator, TokenKind::Keyword(Keyword::And | Keyword::Or))
                })
                .map(|(left, _, right)| (left, right))
        });

        self.node(self.operands[start]);

        for position in start + 1..self.operands.len() {
            self.gap(Gap::Soft(Place::Between, true));
            self.token();
            self.space();
            self.node(self.operands[position]);
        }

        self.operands.truncate(start);
    }

    pub(crate) fn arguments(&mut self, index: NodeIndex) {
        if matches!(
            self.tree.node(index).kind(),
            NodeKind::Arguments { opening: None, .. }
        ) {
            self.space();
        }

        self.node(index);
    }

    pub(crate) fn access(&mut self, index: NodeIndex) {
        let mut links = Vec::new();
        let mut base = index;
        let mut calls = 0;

        while let Some(receiver) = receiver(self.tree, base) {
            calls += usize::from(matches!(
                self.tree.node(base).tag(),
                Tag::Call | Tag::MethodCall
            ));

            links.push(base);
            base = receiver;
        }

        links.reverse();

        if calls < 2 {
            self.node(base);

            for link in links {
                self.link(link);
            }

            return;
        }

        let mut is_invoked = false;

        let breaks: Vec<_> = links
            .iter()
            .enumerate()
            .map(|(position, link)| {
                let is_break = self.is_break(*link, &links[position + 1..], is_invoked);

                is_invoked |= matches!(self.tree.node(*link).tag(), Tag::Call | Tag::MethodCall);

                is_break
            })
            .collect();

        let head = breaks
            .iter()
            .position(|is_break| *is_break)
            .unwrap_or(links.len());

        self.hug(|builder| {
            builder.node(base);

            for link in &links[..head] {
                builder.link(*link);
            }

            builder.indent(Nesting::Continuation, |builder| {
                let mut is_broken = false;

                for (link, is_break) in links.iter().zip(&breaks).skip(head) {
                    if *is_break {
                        is_broken |= builder.gap(Gap::Soft(Place::Between, false));
                    }

                    builder.link(*link);
                }

                is_broken
            })
        });
    }

    fn is_break(&self, link: NodeIndex, following: &[NodeIndex], is_invoked: bool) -> bool {
        match self.tree.node(link).kind() {
            NodeKind::MethodCall { .. } => true,

            NodeKind::Call { callee, arguments } => {
                let mut callee = callee;

                while let NodeKind::Instantiate { expression, .. } = self.tree.node(callee).kind() {
                    callee = expression;
                }

                let is_bare = matches!(
                    self.tree.node(arguments).kind(),
                    NodeKind::Arguments { opening: None, .. }
                );

                is_invoked && is_bare && self.tree.node(callee).tag() != Tag::Field
            }

            NodeKind::Field { .. } => following
                .iter()
                .map(|link| self.tree.node(*link).tag())
                .find(|tag| *tag != Tag::Instantiate)
                .is_some_and(|tag| tag == Tag::Call),

            _ => false,
        }
    }

    fn link(&mut self, index: NodeIndex) {
        match self.tree.node(index).kind() {
            NodeKind::MethodCall {
                method,
                instantiation,
                arguments,
                ..
            } => {
                self.token();
                self.node(method);

                if let Some(instantiation) = instantiation {
                    self.node(instantiation);
                }

                self.arguments(arguments);
            }

            NodeKind::Call { arguments, .. } => self.arguments(arguments),

            NodeKind::Field { name, .. } => {
                self.token();
                self.node(name);
            }

            NodeKind::Index { key, .. } => self.delimited(key),
            NodeKind::Instantiate { arguments, .. } => self.node(arguments),
            _ => {}
        }
    }

    pub(crate) fn selection(&mut self, mut index: NodeIndex) {
        self.group(Layout::Fit, |builder| {
            let mut branches = Vec::new();

            while let NodeKind::Conditional {
                condition,
                truthy,
                else_keyword,
                falsy,
                ..
            } = builder.tree.node(index).kind()
            {
                branches.push((condition, truthy));
                index = falsy;

                if else_keyword.is_some() {
                    break;
                }
            }

            builder.group(Layout::Fit, |builder| {
                builder.token();

                builder.indent(Nesting::Broken, |builder| {
                    builder.selector(branches[0].0);
                });
            });

            builder.indent(Nesting::Broken, |builder| {
                builder.choice(branches[0].1);

                for (condition, truthy) in &branches[1..] {
                    builder.gap(Gap::Soft(Place::Between, true));

                    builder.group(Layout::Fit, |builder| {
                        builder.token();
                        builder.selector(*condition);
                    });

                    builder.choice(*truthy);
                }

                builder.gap(Gap::Soft(Place::Between, true));
                builder.token();
                builder.choice(index);
            });
        });
    }

    fn selector(&mut self, condition: NodeIndex) {
        self.indent(Nesting::Broken, |builder| {
            builder.gap(Gap::Soft(Place::Between, true));
            builder.condition(condition);
        });

        self.gap(Gap::Soft(Place::Between, true));
        self.token();
    }

    fn choice(&mut self, value: NodeIndex) {
        self.indent(Nesting::Broken, |builder| {
            builder.gap(Gap::Soft(Place::Between, true));
            builder.node(value);
        });
    }

    pub(crate) fn interpolation(&mut self, segments: &[ListEntry]) {
        for segment in segments {
            if self.current().kind == TokenKind::Symbol(Symbol::LeftBrace) {
                self.space();
            }

            self.node(segment.node);
        }
    }
}

fn receiver(tree: &Tree<'_>, index: NodeIndex) -> Option<NodeIndex> {
    match tree.node(index).kind() {
        NodeKind::Call { callee, .. } => Some(callee),

        NodeKind::MethodCall { receiver, .. }
        | NodeKind::Field { receiver, .. }
        | NodeKind::Index { receiver, .. } => Some(receiver),

        NodeKind::Instantiate { expression, .. } => Some(expression),
        _ => None,
    }
}

fn operation(tree: &Tree<'_>, index: NodeIndex) -> Option<(NodeIndex, TokenKind, NodeIndex)> {
    let (left, operator, right) = match tree.node(index).kind() {
        NodeKind::Binary {
            left,
            operator,
            right,
        } => (left, operator, right),

        NodeKind::Assertion {
            expression,
            operator,
            annotation,
        } => (expression, operator, annotation),

        _ => return None,
    };

    Some((left, tree.token(operator).kind, right))
}

fn family(operator: TokenKind) -> TokenKind {
    match operator {
        TokenKind::Symbol(Symbol::Add | Symbol::Subtract) => TokenKind::Symbol(Symbol::Add),

        TokenKind::Symbol(
            Symbol::Multiply | Symbol::Divide | Symbol::FloorDivide | Symbol::Modulo,
        ) => TokenKind::Symbol(Symbol::Multiply),

        _ => operator,
    }
}
