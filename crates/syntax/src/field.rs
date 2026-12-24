use std::collections::HashMap;

use vermis::tree::{NodeIndex, NodeKind};

use super::{Access, BindingKind, File, Target, unwrap};

#[derive(Clone, Copy)]
pub(crate) struct Field {
    pub(crate) start: usize,
    pub(crate) is_function: bool,
}

pub(crate) type Slot = (bool, usize);

pub(crate) fn slot(target: Target) -> Slot {
    match target {
        Target::Binding(index) => (true, index.get()),
        Target::Global(index) => (false, index.get()),
    }
}

pub(crate) fn fields(file: &File) -> HashMap<(Slot, &[u8]), Field> {
    let tree = file.tree();
    let names = file.names();
    let mut found = HashMap::new();

    let mut add = |table: Target, name: NodeIndex, is_function: bool| {
        found
            .entry((slot(table), tree.text(name)))
            .or_insert_with(|| Field {
                start: file.node(name).start,
                is_function,
            });
    };

    for (index, binding) in names.bindings() {
        let Some(value) = binding.value.map(|value| unwrap(tree, value)) else {
            continue;
        };

        let NodeKind::Table { fields, .. } = tree.node(value).kind() else {
            continue;
        };

        for field in tree.list(fields) {
            if let NodeKind::TableField {
                opening: None,
                key: Some(key),
                value,
                ..
            } = tree.node(field.node).kind()
            {
                add(Target::Binding(index), key, is_function(file, value));
            }
        }
    }

    for node in tree.nodes() {
        match tree.node(node).kind() {
            NodeKind::FunctionName { path, method, .. } => {
                let (table, name) = match (tree.list(path), method) {
                    ([table], Some(method)) => (table.node, method),
                    ([table, name], None) => (table.node, name.node),
                    _ => continue,
                };

                if let Some(table) = names.target(table) {
                    add(table, name, true);
                }
            }

            NodeKind::Assignment {
                targets, values, ..
            } => {
                let values = tree.list(values);

                for (index, target) in tree.list(targets).iter().enumerate() {
                    if let NodeKind::Field { receiver, name, .. } = tree.node(target.node).kind()
                        && let Some(table) = names.target(unwrap(tree, receiver))
                    {
                        let is_function = values
                            .get(index)
                            .is_some_and(|value| is_function(file, value.node));

                        add(table, name, is_function);
                    }
                }
            }

            _ => {}
        }
    }

    found
}

pub(crate) fn is_function(file: &File, value: NodeIndex) -> bool {
    let tree = file.tree();
    let names = file.names();
    let value = unwrap(tree, value);

    match tree.node(value).kind() {
        NodeKind::Function { .. } => true,

        NodeKind::Name { .. } => {
            let Some(target @ Target::Binding(index)) = names.target(value) else {
                return false;
            };

            let binding = names.binding(index);

            let is_declared = binding.kind == BindingKind::Function
                || binding.value.is_some_and(|value| {
                    matches!(
                        tree.node(unwrap(tree, value)).kind(),
                        NodeKind::Function { .. }
                    )
                });

            is_declared
                && names
                    .uses(target)
                    .iter()
                    .all(|usage| usage.access == Access::Read)
        }

        _ => false,
    }
}
