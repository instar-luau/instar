use std::{collections::HashSet, ops::Range};

use vermis::tree::{NodeIndex, NodeKind, Tag, Tree};

use super::position::{around, checked, is_immediate, is_last_value, statement};
use crate::{Edit, File, Target, is_name, unwrap};

/// Edits that move an expression to a variable.
#[derive(Clone, Debug)]
pub struct Extraction {
    /// Edits to make together.
    pub edits: Vec<Edit>,

    /// Offset between the arguments of the expression, if it is a call that the code around it
    /// takes every result of. A variable only holds the first.
    pub arguments: Option<usize>,
}

/// Declares a variable with the selected expression above the statement around it.
///
/// Returns nothing if the range is no expression, or if the code might not always run it, or runs
/// it more than once.
#[must_use]
pub fn extract_variable(file: &File, range: &Range<usize>, keyword: &str) -> Option<Extraction> {
    if file.errors().len() > 0 {
        return None;
    }

    let text = file.text();
    let tree = file.tree();
    let range = trim(text, range);
    let nodes = selected(file, &range)?;
    let nodes = &nodes[statement(tree, &nodes)?..];

    let [.., parent, node] = *nodes else {
        return None;
    };

    if !is_immediate(tree, nodes) || is_declared(tree, parent) {
        return None;
    }

    let base = match tree.node(node).kind() {
        NodeKind::Field { name, .. } => lower(&text[file.node(name)]),
        _ => None,
    };

    let name = unique(file, base.as_deref().unwrap_or("value"));
    let start = file.node(nodes[0]).start;

    let ending = match text.find('\n') {
        Some(end) if text[..end].ends_with('\r') => "\r\n",
        _ => "\n",
    };

    let declaration = format!(
        "{keyword} {name} = {}{ending}{}",
        &text[range.clone()],
        margin(text, start),
    );

    let edits = if start == range.start {
        vec![Edit {
            range,
            replacement: declaration + &name,
        }]
    } else {
        vec![
            Edit {
                range: start..start,
                replacement: declaration,
            },
            Edit {
                range,
                replacement: name,
            },
        ]
    };

    Some(Extraction {
        edits: checked(file, edits)?,
        arguments: arguments(file, parent, node),
    })
}

fn trim(text: &str, range: &Range<usize>) -> Range<usize> {
    let selected = &text[range.clone()];
    let start = range.start + selected.len() - selected.trim_start().len();

    start..start + selected.trim().len()
}

fn selected(file: &File, range: &Range<usize>) -> Option<Vec<NodeIndex>> {
    let tree = file.tree();
    let mut nodes = around(file, range);

    let position = nodes.windows(2).position(|pair| {
        file.node(pair[1]) == *range
            && is_expression(tree, pair[1])
            && is_replaceable(tree, pair[0], pair[1])
    })?;

    nodes.truncate(position + 2);

    let is_type = nodes
        .iter()
        .any(|node| tree.node(*node).tag() == Tag::TypeOf);

    (!is_type && !is_fixed(file, &nodes)).then_some(nodes)
}

fn is_fixed(file: &File, nodes: &[NodeIndex]) -> bool {
    let tree = file.tree();

    let [around @ .., node] = nodes else {
        return false;
    };

    let is_needed = around
        .last()
        .is_some_and(|parent| match tree.node(*parent).kind() {
            NodeKind::Local { .. } | NodeKind::Constant { .. } => {
                is_import(file, unwrap(tree, *node))
            }

            NodeKind::Index { key, .. } | NodeKind::TableField { key: Some(key), .. } => {
                key == *node && tree.node(key).tag() == Tag::String
            }

            _ => false,
        });

    is_needed || around.iter().any(|node| is_import(file, *node))
}

fn is_import(file: &File, node: NodeIndex) -> bool {
    let tree = file.tree();

    matches!(
        tree.node(node).kind(),
        NodeKind::Call { callee, .. }
            if tree.text(callee) == b"require"
                && matches!(file.names().target(callee), Some(Target::Global(_)))
    )
}

fn is_expression(tree: &Tree<'_>, node: NodeIndex) -> bool {
    matches!(
        tree.node(node).tag(),
        Tag::Name
            | Tag::Number
            | Tag::String
            | Tag::Boolean
            | Tag::Nil
            | Tag::Unary
            | Tag::Binary
            | Tag::Group
            | Tag::Call
            | Tag::MethodCall
            | Tag::Field
            | Tag::Index
            | Tag::Assertion
            | Tag::Conditional
            | Tag::Interpolation
            | Tag::Table
            | Tag::Function
    )
}

fn is_replaceable(tree: &Tree<'_>, parent: NodeIndex, child: NodeIndex) -> bool {
    match tree.node(parent).kind() {
        NodeKind::Local { values, .. }
        | NodeKind::Constant { values, .. }
        | NodeKind::Assignment { values, .. }
        | NodeKind::Return { values, .. }
        | NodeKind::GenericFor { values, .. }
        | NodeKind::Arguments {
            opening: Some(_),
            values,
            ..
        } => tree.list(values).iter().any(|entry| entry.node == child),

        NodeKind::CompoundAssignment { value, .. } => value == child,

        NodeKind::Branch { condition, .. } => condition == child,

        NodeKind::NumericFor {
            start, end, step, ..
        } => start == child || end == child || step == Some(child),

        NodeKind::Call { callee, .. } => callee == child,

        NodeKind::MethodCall { receiver, .. } | NodeKind::Field { receiver, .. } => {
            receiver == child
        }

        NodeKind::TableField {
            opening,
            key,
            value,
            ..
        } => value == child || opening.is_some() && key == Some(child),

        NodeKind::Interpolation { .. } => tree.node(child).tag() != Tag::String,

        NodeKind::Unary { .. }
        | NodeKind::Binary { .. }
        | NodeKind::Group { .. }
        | NodeKind::Index { .. }
        | NodeKind::Assertion { .. }
        | NodeKind::Conditional { .. } => true,

        _ => false,
    }
}

fn is_declared(tree: &Tree<'_>, parent: NodeIndex) -> bool {
    matches!(
        tree.node(parent).kind(),
        NodeKind::Local { values, .. } | NodeKind::Constant { values, .. } if values.len() == 1
    )
}

fn arguments(file: &File, parent: NodeIndex, node: NodeIndex) -> Option<usize> {
    let tree = file.tree();

    let (NodeKind::Call { arguments, .. } | NodeKind::MethodCall { arguments, .. }) =
        tree.node(node).kind()
    else {
        return None;
    };

    let is_last = match tree.node(parent).kind() {
        NodeKind::TableField { opening, key, .. } => opening.is_none() && key.is_none(),
        _ => is_last_value(tree, parent, node),
    };

    is_last.then(|| file.node(arguments).start + 1)
}

fn unique(file: &File, base: &str) -> String {
    let names = file.names();

    let used: HashSet<_> = names
        .bindings()
        .filter_map(|(_, binding)| binding.name)
        .chain(names.globals().map(|(_, global)| global.name))
        .map(|name| &file.text()[file.node(name)])
        .collect();

    let mut name = base.to_owned();
    let mut suffix = 2;

    while used.contains(name.as_str()) {
        name = format!("{base}{suffix}");
        suffix += 1;
    }

    name
}

fn lower(name: &str) -> Option<String> {
    let lowered = if name.bytes().any(|byte| byte.is_ascii_lowercase()) {
        let mut name = name.to_owned();
        name[..1].make_ascii_lowercase();

        name
    } else {
        name.to_ascii_lowercase()
    };

    is_name(&lowered).then_some(lowered)
}

fn margin(text: &str, offset: usize) -> &str {
    let start = text[..offset].rfind('\n').map_or(0, |end| end + 1);
    let line = &text[start..offset];

    &line[..line.len() - line.trim_start().len()]
}
