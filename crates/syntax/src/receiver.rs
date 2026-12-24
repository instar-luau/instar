use std::collections::HashMap;

use vermis::tree::{NodeIndex, NodeKind};

use super::{
    BindingKind, File, Target,
    field::{fields, slot},
    unwrap,
};

/// Finds where the table of a method declares the members that the method uses through `self`.
///
/// Both sides are byte offsets of names. Luau does not infer what `self` is in such methods.
#[must_use]
pub fn siblings(file: &File) -> HashMap<usize, usize> {
    let tree = file.tree();
    let names = file.names();

    let owners: HashMap<usize, Target> = names
        .bindings()
        .filter(|(_, binding)| binding.kind == BindingKind::Receiver)
        .filter_map(|(index, binding)| Some((index.get(), owner(file, binding.declaration)?)))
        .collect();

    if owners.is_empty() {
        return HashMap::new();
    }

    let declared = fields(file);

    tree.nodes()
        .filter_map(|node| {
            let (receiver, name) = match tree.node(node).kind() {
                NodeKind::Field { receiver, name, .. } => (receiver, name),

                NodeKind::MethodCall {
                    receiver, method, ..
                } => (receiver, method),

                _ => return None,
            };

            let Target::Binding(index) = names.target(unwrap(tree, receiver))? else {
                return None;
            };

            let owner = *owners.get(&index.get())?;
            let found = declared.get(&(slot(owner), tree.text(name)))?;

            Some((file.node(name).start, found.start))
        })
        .collect()
}

fn owner(file: &File, function: NodeIndex) -> Option<Target> {
    let tree = file.tree();

    let NodeKind::Function {
        name: Some(name), ..
    } = tree.node(function).kind()
    else {
        return None;
    };

    let NodeKind::FunctionName {
        path,
        method: Some(_),
        ..
    } = tree.node(name).kind()
    else {
        return None;
    };

    match tree.list(path) {
        [table] => file.names().target(table.node),
        _ => None,
    }
}
