use vermis::{
    token::TokenKind,
    tree::{ListEntry, NodeIndex, NodeKind, Tag},
};

use super::cursor::{Builder, Gap, Place};
use crate::document::{BREAK, Layout, Nesting, Step};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Entries {
    Statements,
    Fields,
}

impl Builder<'_> {
    pub(crate) fn list(&mut self, entries: &[ListEntry]) -> bool {
        let mut is_broken = false;

        for (position, entry) in entries.iter().enumerate() {
            if position > 0 {
                is_broken |= self.gap(Gap::Soft(Place::Between, true));
            }

            is_broken |= self.entry(*entry);
        }

        is_broken
    }

    pub(crate) fn entry(&mut self, entry: ListEntry) -> bool {
        self.node(entry.node);

        entry.separator.is_some() && self.comma()
    }

    pub(crate) fn hanging(&mut self, entries: &[ListEntry]) {
        let [first, rest @ ..] = entries else {
            return;
        };

        self.hug(|builder| {
            let mut is_broken = builder.entry(*first);

            builder.indent(Nesting::Broken, |builder| {
                for entry in rest {
                    is_broken |= builder.gap(Gap::Soft(Place::Between, true));
                    is_broken |= builder.entry(*entry);
                }

                is_broken
            })
        });
    }

    pub(crate) fn collection(&mut self, layout: Layout, entries: &[ListEntry]) {
        if entries.is_empty() && self.is_bare() {
            self.token();
            self.token();

            return;
        }

        if let [entry] = entries
            && entry.separator.is_none()
            && self.is_enclosed(entry.node)
        {
            self.token();
            self.node(entry.node);
            self.token();

            return;
        }

        let content = |builder: &mut Self| {
            builder.token();

            let is_broken = builder.indent(Nesting::Broken, |builder| {
                if entries.is_empty() {
                    return builder.gap(Gap::Soft(Place::Whole, false));
                }

                let is_open = builder.gap(Gap::Soft(Place::Open, false));
                let is_broken = builder.list(entries);

                builder.gap(Gap::Soft(Place::Close, false)) || is_broken || is_open
            });

            builder.token();

            is_broken
        };

        if layout == Layout::Hug {
            self.hug(content);
        } else {
            self.group(layout, |builder| {
                content(builder);
            });
        }
    }

    pub(crate) fn is_enclosed(&self, index: NodeIndex) -> bool {
        let node = self.tree.node(index);

        let has_delimiters = match node.tag() {
            Tag::Group | Tag::TypeGroup | Tag::Table | Tag::TypeTable => true,

            Tag::Function => matches!(node.kind(), NodeKind::Function { name: None, .. }),
            _ => false,
        };

        has_delimiters && !self.is_commented(index)
    }

    pub(crate) fn delimited(&mut self, inner: NodeIndex) {
        if self.is_enclosed(inner) {
            self.token();
            self.node(inner);
            self.token();

            return;
        }

        let start = self.tree.node(inner).tokens().start;
        let is_spaced = self.tree.token(start).kind == TokenKind::RawString;

        self.group(Layout::Fit, |builder| {
            builder.token();

            builder.indent(Nesting::Broken, |builder| {
                builder.gap(Gap::Soft(Place::Open, is_spaced));
                builder.node(inner);
                builder.gap(Gap::Soft(Place::Close, false));
            });

            builder.token();
        });
    }

    pub(crate) fn framed(&mut self, content: impl FnOnce(&mut Self)) {
        self.group(Layout::Fit, |builder| {
            builder.token();

            builder.indent(Nesting::Broken, |builder| {
                builder.gap(Gap::Soft(Place::Open, true));
                content(builder);
                builder.gap(Gap::Soft(Place::Close, true));
            });

            builder.token();
        });
    }

    pub(crate) fn table(&mut self, fields: &[ListEntry], element: Option<NodeIndex>) {
        if fields.is_empty() && element.is_none() && self.is_bare() {
            self.token();
            self.token();

            return;
        }

        let is_expanded = fields.last().is_some_and(|field| field.separator.is_some());

        self.group(Layout::Table, |builder| {
            builder.token();

            builder.indent(Nesting::Broken, |builder| {
                if is_expanded {
                    builder.document.push(Step::Force, BREAK);
                }

                if let Some(element) = element {
                    builder.gap(Gap::Soft(Place::Open, true));

                    if builder.tree.node(element).tokens().start.get() > builder.token {
                        builder.token();
                        builder.space();
                    }

                    builder.node(element);
                    builder.gap(Gap::Soft(Place::Close, true));
                } else {
                    builder.entries(fields, Entries::Fields);
                }
            });

            builder.token();
        });
    }

    pub(crate) fn field(&mut self, is_index: bool, key: Option<NodeIndex>, value: NodeIndex) {
        if let Some(key) = key {
            if is_index {
                self.delimited(key);
            } else {
                self.node(key);
            }

            self.space();
            self.token();
            self.space();
        }

        self.node(value);
    }
}
