use std::ops::Range;

use vermis::tree::{NodeIndex, NodeKind};

use super::{File, unwrap};

/// What a symbol is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SymbolKind {
    /// Function that is declared or called with a dot, or a variable with one.
    Function,

    /// Function that is declared with a colon.
    Method,

    /// Variable that can change.
    Variable,

    /// Variable that cannot change.
    Constant,

    /// Type alias.
    Type,

    /// Class, whose children are its members.
    Class,

    /// Field of a table, table type, or class.
    Property,
}

/// Declaration with the ones inside it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Symbol {
    /// Name as it is written.
    pub name: String,

    /// What the name stands for.
    pub kind: SymbolKind,

    /// Byte range of the whole declaration.
    pub range: Range<usize>,

    /// Byte range of the name.
    pub selection: Range<usize>,

    /// Declarations inside this one, in order.
    pub children: Vec<Self>,
}

/// Lists the declarations of a file.
#[must_use]
pub fn outline(file: &File) -> Vec<Symbol> {
    let mut symbols = Vec::new();

    Outline { file }.visit(file.tree().root(), &mut symbols);

    symbols
}

struct Outline<'file> {
    file: &'file File,
}

impl Outline<'_> {
    fn is_function(&self, value: NodeIndex) -> bool {
        let tree = self.file.tree();

        matches!(
            tree.node(unwrap(tree, value)).kind(),
            NodeKind::Function { .. }
        )
    }

    fn add(
        &self,
        name: NodeIndex,
        kind: SymbolKind,
        declaration: NodeIndex,
        content: impl IntoIterator<Item = NodeIndex>,
        symbols: &mut Vec<Symbol>,
    ) {
        let selection = self.file.node(name);

        if selection.is_empty() {
            return;
        }

        let mut children = Vec::new();

        for node in content {
            self.visit(node, &mut children);
        }

        symbols.push(Symbol {
            name: self.file.text()[selection.clone()].to_owned(),
            kind,
            range: self.file.node(declaration),
            selection,
            children,
        });
    }

    fn visit(&self, node: NodeIndex, symbols: &mut Vec<Symbol>) {
        let tree = self.file.tree();

        match tree.node(node).kind() {
            kind @ (NodeKind::Local {
                bindings, values, ..
            }
            | NodeKind::Constant {
                bindings, values, ..
            }) => {
                for (index, binding) in tree.list(bindings).iter().enumerate() {
                    let NodeKind::Binding { name, .. } = tree.node(binding.node).kind() else {
                        continue;
                    };

                    let value = tree.list(values).get(index).map(|value| value.node);

                    let kind = if value.is_some_and(|value| self.is_function(value)) {
                        SymbolKind::Function
                    } else if matches!(kind, NodeKind::Constant { .. }) {
                        SymbolKind::Constant
                    } else {
                        SymbolKind::Variable
                    };

                    self.add(name, kind, node, value, symbols);
                }
            }

            NodeKind::Function {
                name: Some(name),
                body,
                ..
            } => {
                let kind = match tree.node(name).kind() {
                    NodeKind::FunctionName {
                        method: Some(_), ..
                    } => SymbolKind::Method,

                    _ => SymbolKind::Function,
                };

                self.add(name, kind, node, body, symbols);
            }

            NodeKind::TypeAlias {
                name, annotation, ..
            } => self.add(name, SymbolKind::Type, node, [annotation], symbols),

            NodeKind::Class { name, members, .. } => self.add(
                name,
                SymbolKind::Class,
                node,
                tree.list(members).iter().map(|member| member.node),
                symbols,
            ),

            NodeKind::TableField {
                opening: None,
                key: Some(name),
                value,
                ..
            } => {
                let kind = if self.is_function(value) {
                    SymbolKind::Function
                } else {
                    SymbolKind::Property
                };

                self.add(name, kind, node, [value], symbols);
            }

            NodeKind::TypeField {
                opening: None,
                key: name,
                annotation,
                ..
            } => self.add(name, SymbolKind::Property, node, [annotation], symbols),

            NodeKind::Property { binding, .. } => {
                if let NodeKind::Binding { name, .. } = tree.node(binding).kind() {
                    self.add(name, SymbolKind::Property, node, None, symbols);
                }
            }

            _ => {
                for child in tree.node(node).children() {
                    self.visit(child, symbols);
                }
            }
        }
    }
}
