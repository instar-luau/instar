use std::ops::Range;

use vermis::{
    token::{Symbol, TokenKind},
    tree::{NodeIndex, NodeKind, Tag, Tree},
};

use super::position::{around, checked, is_immediate, is_last_value, statement};
use crate::{Access, Binding, BindingKind, Edit, File, Target, Use, ancestry};

/// Replaces a variable with its value and removes the declaration.
///
/// Returns the name of the variable with the edits, or nothing if there is no variable at the
/// offset or if computing its value elsewhere could change what the code does.
#[must_use]
pub fn inline_variable(file: &File, offset: usize) -> Option<(&str, Vec<Edit>)> {
    if file.errors().len() > 0 {
        return None;
    }

    let tree = file.tree();
    let names = file.names();
    let target = names.target(*ancestry(file, offset).last()?)?;

    let Target::Binding(index) = target else {
        return None;
    };

    let binding = names.binding(index);
    let value = binding.value?;
    let declaration = around(file, &file.node(binding.declaration));
    let used = names.uses(target);

    let is_removable = binding.kind == BindingKind::Variable
        && !binding.is_exported
        && is_single(tree, binding.declaration)
        && declaration
            .windows(2)
            .any(|pair| pair[1] == binding.declaration && tree.node(pair[0]).tag() == Tag::Block);

    if !is_removable
        || used.is_empty()
        || is_changed(file, target)
        || !has_same_names(file, binding, used)
        || !is_constant(file, value) && !is_next(file, binding.declaration, used)
    {
        return None;
    }

    let mut edits = vec![Edit::removal(file, file.node(binding.declaration))];

    for usage in used {
        edits.push(Edit {
            range: file.node(usage.node),
            replacement: replacement(file, binding, value, usage.node)?,
        });
    }

    Some((name(file, binding), checked(file, edits)?))
}

fn is_single(tree: &Tree<'_>, declaration: NodeIndex) -> bool {
    matches!(
        tree.node(declaration).kind(),
        NodeKind::Local { bindings, values, .. } | NodeKind::Constant { bindings, values, .. }
            if bindings.len() == 1 && values.len() == 1
    )
}

fn has_same_names(file: &File, declared: &Binding, used: &[Use]) -> bool {
    let declaration = file.node(declared.declaration);
    let end = used.iter().map(|usage| file.node(usage.node).end).max();

    uses(file, &declaration).into_iter().all(|usage| {
        let text = &file.text()[file.node(usage.node)];

        file.names().bindings().all(|(index, binding)| {
            let is_later = binding.name.is_none_or(|name| {
                let start = file.node(name).start;

                declaration.end <= start && Some(start) < end
            });

            Target::Binding(index) == usage.target || !is_later || name(file, binding) != text
        })
    })
}

fn uses<'file>(file: &'file File, range: &Range<usize>) -> Vec<&'file Use> {
    let names = file.names();

    let targets = names
        .bindings()
        .map(|(index, _)| Target::Binding(index))
        .chain(names.globals().map(|(index, _)| Target::Global(index)));

    targets
        .flat_map(|target| names.uses(target))
        .filter(|usage| {
            let node = file.node(usage.node);

            range.start <= node.start && node.end <= range.end
        })
        .collect()
}

fn is_changed(file: &File, target: Target) -> bool {
    file.names()
        .uses(target)
        .iter()
        .any(|usage| matches!(usage.access, Access::Write | Access::Update))
}

fn name<'file>(file: &'file File, binding: &Binding) -> &'file str {
    binding
        .name
        .map_or("self", |name| &file.text()[file.node(name)])
}

fn is_constant(file: &File, value: NodeIndex) -> bool {
    let tree = file.tree();

    let is_plain = |node: NodeIndex| match tree.node(node).kind() {
        NodeKind::Name { .. } => file
            .names()
            .target(node)
            .is_none_or(|target| !is_changed(file, target)),

        NodeKind::Function { .. }
        | NodeKind::Table { .. }
        | NodeKind::Call { .. }
        | NodeKind::MethodCall { .. }
        | NodeKind::Field { .. }
        | NodeKind::Index { .. }
        | NodeKind::Variadic { .. } => false,

        _ => true,
    };

    is_plain(value) && tree.node(value).descendants().all(is_plain)
}

fn is_next(file: &File, declaration: NodeIndex, used: &[Use]) -> bool {
    let tree = file.tree();

    let [usage] = used else {
        return false;
    };

    let range = file.node(usage.node);
    let nodes = around(file, &range);

    let Some(position) = statement(tree, &nodes) else {
        return false;
    };

    let NodeKind::Block { statements } = tree.node(nodes[position - 1]).kind() else {
        return false;
    };

    let is_after = tree
        .list(statements)
        .windows(2)
        .any(|pair| pair[0].node == declaration && pair[1].node == nodes[position]);

    let runs_before = tree.node(nodes[position]).descendants().any(|node| {
        matches!(tree.node(node).tag(), Tag::Call | Tag::MethodCall)
            && file.node(node).end <= range.start
    });

    is_after && !runs_before && is_immediate(tree, &nodes[position..])
}

fn replacement(
    file: &File,
    binding: &Binding,
    value: NodeIndex,
    usage: NodeIndex,
) -> Option<String> {
    let tree = file.tree();
    let range = file.node(usage);
    let nodes = around(file, &range);
    let parent = *nodes.iter().rev().find(|node| file.node(**node) != range)?;
    let mut text = file.text()[file.node(value)].to_owned();
    let mut tag = tree.node(value).tag();

    if let Some(annotation) = annotation(tree, binding.declaration) {
        if is_operation(tag) {
            text = format!("({text})");
        }

        text = format!("{text} :: {}", &file.text()[file.node(annotation)]);
        tag = Tag::Assertion;
    }

    if needs_parentheses(tree, parent, usage, tag) {
        text = format!("({text})");
    }

    let is_statement = statement(tree, &nodes)
        .is_some_and(|position| file.node(nodes[position]).start == range.start);

    (!is_statement || !text.starts_with('(')).then_some(text)
}

fn annotation(tree: &Tree<'_>, declaration: NodeIndex) -> Option<NodeIndex> {
    tree.node(declaration)
        .children()
        .find_map(|child| match tree.node(child).kind() {
            NodeKind::Binding { annotation, .. } => annotation,
            _ => None,
        })
}

fn is_operation(tag: Tag) -> bool {
    matches!(
        tag,
        Tag::Unary | Tag::Binary | Tag::Assertion | Tag::Conditional | Tag::Function
    )
}

fn needs_parentheses(tree: &Tree<'_>, parent: NodeIndex, usage: NodeIndex, tag: Tag) -> bool {
    match tree.node(parent).kind() {
        NodeKind::Call { callee, .. } if callee == usage => !is_prefix(tag),

        NodeKind::MethodCall { .. } | NodeKind::Field { .. } | NodeKind::Instantiate { .. } => {
            !is_prefix(tag)
        }

        NodeKind::Index { receiver, .. } if receiver == usage => !is_prefix(tag),

        NodeKind::TableField { opening, .. } => is_multiple(tag) && opening.is_none(),
        NodeKind::Interpolation { .. } => tag == Tag::Table,

        NodeKind::Binary { operator, .. } => {
            is_operation(tag)
                || tag == Tag::Number
                    && tree.token(operator).kind == TokenKind::Symbol(Symbol::Concatenate)
        }

        NodeKind::Unary { .. } | NodeKind::Assertion { .. } | NodeKind::Conditional { .. } => {
            is_operation(tag)
        }

        _ => is_multiple(tag) && is_last_value(tree, parent, usage),
    }
}

fn is_prefix(tag: Tag) -> bool {
    matches!(
        tag,
        Tag::Name | Tag::Field | Tag::Index | Tag::Call | Tag::MethodCall | Tag::Group
    )
}

fn is_multiple(tag: Tag) -> bool {
    matches!(tag, Tag::Call | Tag::MethodCall | Tag::Variadic)
}
