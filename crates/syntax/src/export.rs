use std::{collections::BTreeMap, ops::Range};

use vermis::tree::{NodeIndex, NodeKind};

use super::{
    BindingKind, File, Space, Target,
    field::{fields, is_function},
    is_require, unwrap,
};

/// What other modules can use of a file, as far as that shows without types.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Exports {
    /// Fields of the returned table, or exported variables, sorted by name.
    pub members: Vec<Export>,

    /// Exported types, sorted by name.
    pub types: Vec<ExportedType>,

    /// Byte range of the path to a module that the file returns as it is.
    pub source: Option<Range<usize>>,

    /// Whether there are no other members.
    pub is_complete: bool,
}

/// Value that a module exports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Export {
    /// Name of the field or variable.
    pub name: String,

    /// Whether it certainly is a function.
    pub is_function: bool,
}

/// Type that a module exports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportedType {
    /// Name of the type.
    pub name: String,

    /// Declaration of the generics in angle brackets, or an empty text.
    pub parameters: String,

    /// Generics as arguments in angle brackets, or an empty text.
    pub arguments: String,
}

/// Finds what other modules can use of a file.
#[must_use]
pub fn exports(file: &File) -> Exports {
    let names = file.names();
    let mut members = BTreeMap::new();
    let mut types = BTreeMap::new();

    let mut exports = Exports {
        is_complete: true,
        ..Exports::default()
    };

    for (_, binding) in names.bindings() {
        let Some(name) = binding.name.filter(|_| binding.is_exported) else {
            continue;
        };

        if binding.kind.space() == Space::Type || binding.kind == BindingKind::Class {
            types
                .entry(text(file, name))
                .or_insert_with(|| generics(file, binding.declaration));
        }

        if binding.kind.space() == Space::Value {
            members.insert(text(file, name), is_function(file, name));
        }
    }

    if let Some(value) = returned(file) {
        let mut members = Members {
            file,
            exports: &mut exports,
            members: &mut members,
        };

        members.collect(value);
    }

    exports.members = members
        .into_iter()
        .map(|(name, is_function)| Export { name, is_function })
        .collect();

    exports.types = types
        .into_iter()
        .map(|(name, (parameters, arguments))| ExportedType {
            name,
            parameters,
            arguments,
        })
        .collect();

    exports
}

fn text(file: &File, node: NodeIndex) -> String {
    file.text()[file.node(node)].to_owned()
}

fn returned(file: &File) -> Option<NodeIndex> {
    let tree = file.tree();

    let NodeKind::Root { block, .. } = tree.node(tree.root()).kind() else {
        return None;
    };

    let NodeKind::Block { statements } = tree.node(block).kind() else {
        return None;
    };

    let NodeKind::Return { values, .. } = tree.node(tree.list(statements).last()?.node).kind()
    else {
        return None;
    };

    match tree.list(values) {
        [value] => Some(value.node),
        _ => None,
    }
}

struct Members<'file> {
    file: &'file File,
    exports: &'file mut Exports,
    members: &'file mut BTreeMap<String, bool>,
}

impl Members<'_> {
    fn collect(&mut self, value: NodeIndex) {
        let tree = self.file.tree();
        let value = unwrap(tree, value);

        match tree.node(value).kind() {
            NodeKind::Table { fields, .. } => {
                for field in tree.list(fields) {
                    if let NodeKind::TableField {
                        opening: None,
                        key: Some(key),
                        value,
                        ..
                    } = tree.node(field.node).kind()
                    {
                        self.members
                            .entry(text(self.file, key))
                            .or_insert_with(|| is_function(self.file, value));
                    }
                }
            }

            NodeKind::Name { .. } => self.variable(value),

            NodeKind::Call { callee, arguments } => {
                let NodeKind::Arguments { values, .. } = tree.node(arguments).kind() else {
                    return;
                };

                let first = tree.list(values).first().map(|entry| entry.node);

                match (tree.text(unwrap(tree, callee)), first) {
                    (_, Some(path)) if is_require(self.file, value) => {
                        self.exports.source = Some(self.file.node(path));
                    }

                    (b"table.freeze", Some(table)) => self.collect(table),

                    (b"setmetatable", Some(table)) => {
                        self.collect(table);
                        self.exports.is_complete = false;
                    }

                    _ => self.exports.is_complete = false,
                }
            }

            NodeKind::Function { .. } | NodeKind::String { .. } | NodeKind::Number { .. } => {}
            _ => self.exports.is_complete = false,
        }
    }

    fn variable(&mut self, name: NodeIndex) {
        let names = self.file.names();

        let Some(target @ Target::Binding(index)) = names.target(name) else {
            self.exports.is_complete = false;

            return;
        };

        for ((table, name), field) in fields(self.file) {
            if table == target {
                self.members.insert(
                    String::from_utf8_lossy(name).into_owned(),
                    field.is_function,
                );
            }
        }

        let value = names
            .binding(index)
            .value
            .filter(|value| self.file.node(*value).end <= self.file.node(name).start);

        match value {
            Some(value) => self.collect(value),
            None if names.binding(index).kind == BindingKind::Function => {}
            None => self.exports.is_complete = false,
        }
    }
}

fn generics(file: &File, declaration: NodeIndex) -> (String, String) {
    let tree = file.tree();

    let NodeKind::TypeAlias {
        generics: Some(generics),
        ..
    } = tree.node(declaration).kind()
    else {
        return Default::default();
    };

    let NodeKind::Generics { parameters, .. } = tree.node(generics).kind() else {
        return Default::default();
    };

    let mut names = Vec::new();
    let mut defaults = Vec::new();

    for parameter in tree.list(parameters) {
        let NodeKind::Generic {
            name,
            ellipsis,
            default,
            ..
        } = tree.node(parameter.node).kind()
        else {
            return Default::default();
        };

        let suffix = if ellipsis.is_some() { "..." } else { "" };

        names.push(format!("{}{suffix}", text(file, name)));
        defaults.push(default);
    }

    let are_portable = defaults
        .iter()
        .flatten()
        .all(|default| is_portable(file, *default));

    let parameters: Vec<_> = names
        .iter()
        .zip(&defaults)
        .map(|(name, default)| match default {
            Some(default) if are_portable => format!("{name} = {}", text(file, *default)),
            _ => name.clone(),
        })
        .collect();

    (
        format!("<{}>", parameters.join(", ")),
        format!("<{}>", names.join(", ")),
    )
}

fn is_portable(file: &File, annotation: NodeIndex) -> bool {
    let tree = file.tree();
    let names = file.names();

    tree.node(annotation)
        .descendants()
        .chain([annotation])
        .all(|node| match tree.node(node).kind() {
            NodeKind::TypeOf { .. }
            | NodeKind::TypeName {
                namespace: Some(_), ..
            } => false,

            NodeKind::Name { .. } => match names.target(node) {
                Some(Target::Binding(index)) => matches!(
                    names.binding(index).kind,
                    BindingKind::Generic | BindingKind::Pack
                ),

                _ => true,
            },

            _ => true,
        })
}
