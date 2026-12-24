use std::collections::HashSet;

use instar_syntax::{File, Target};
use vermis::tree::{NodeIndex, NodeKind};

use super::reference::{Route, Step, route, value};

/// Instance whose type the code of a module depends on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Usage {
    /// Position of the instance in the module's tree.
    pub instance: usize,

    /// Number of steps in the expression that lead to the instance.
    pub depth: usize,

    /// Whether the code may reach everything inside the instance, or only what its class declares.
    pub is_whole: bool,
}

pub(crate) fn usages(file: &File) -> Vec<Vec<Step>> {
    let tree = file.tree();
    let names = file.names();

    let annotated: HashSet<_> = tree
        .nodes()
        .filter_map(|node| match tree.node(node).kind() {
            NodeKind::Binding {
                name,
                annotation: Some(_),
                ..
            } => Some(name.get()),

            _ => None,
        })
        .collect();

    let values: HashSet<_> = names
        .bindings()
        .filter(|(index, binding)| {
            let is_annotated = binding
                .name
                .is_some_and(|name| annotated.contains(&name.get()));

            !is_annotated && !names.uses(Target::Binding(*index)).is_empty()
        })
        .filter_map(|(index, _)| value(names, index))
        .map(NodeIndex::get)
        .collect();

    let mut usages = Vec::new();
    let mut hidden = usize::MAX;

    for node in tree.nodes().rev() {
        if node.get() >= hidden {
            continue;
        }

        hidden = usize::MAX;

        let is_declaration = matches!(
            names.target(node),
            Some(Target::Binding(index)) if names.binding(index).name == Some(node)
        );

        if is_declaration {
            continue;
        }

        let Some(Route::Instance(steps)) = route(tree, names, node) else {
            continue;
        };

        hidden = tree
            .node(node)
            .descendants()
            .next()
            .map_or(usize::MAX, NodeIndex::get);

        if !values.contains(&node.get()) {
            usages.push(steps);
        }
    }

    usages
}
