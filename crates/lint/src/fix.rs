use std::ops::Range;

use instar_syntax::{Binding, Edit, File, Names, Target, unwrap};
use vermis::tree::{NodeIndex, NodeKind, Tree};

use super::{Finding, Rule};

/// Change that resolves a finding.
#[derive(Clone, Debug)]
pub struct Fix {
    /// What the change does.
    pub title: String,

    /// Edits to make together.
    pub edits: Vec<Edit>,

    /// Whether the code keeps doing the same thing.
    pub is_safe: bool,
}

/// Returns the ways to resolve a finding, best first.
///
/// The finding has to come from the same file.
#[must_use]
pub fn fix(file: &File, finding: &Finding) -> Vec<Fix> {
    match finding.rule {
        Rule::SelfAssignment => self_assignment(file, finding).into_iter().collect(),
        Rule::ParenthesizedConditions => parentheses(file, finding.node).into_iter().collect(),
        Rule::UnusedVariable => unused(file, finding.node),
        _ => Vec::new(),
    }
}

fn self_assignment(file: &File, finding: &Finding) -> Option<Fix> {
    let tree = file.tree();
    let names = file.names();

    let NodeKind::Assignment { targets, .. } = tree.node(finding.node).kind() else {
        return None;
    };

    let is_local = tree
        .list(targets)
        .iter()
        .all(|target| matches!(names.target(target.node), Some(Target::Binding(_))));

    (is_local && !has_comment(file, &finding.range)).then(|| Fix {
        title: "Remove the assignment".to_owned(),
        edits: vec![removal(file, finding.range.clone())],
        is_safe: true,
    })
}

fn parentheses(file: &File, condition: NodeIndex) -> Option<Fix> {
    let text = file.text();
    let range = file.node(condition);
    let inner = file.node(unwrap(file.tree(), condition));

    if has_comment(file, &(range.start..inner.start)) || has_comment(file, &(inner.end..range.end))
    {
        return None;
    }

    let mut replacement = text[inner].to_owned();

    let is_word = |character: Option<char>| {
        character.is_some_and(|character| character.is_alphanumeric() || character == '_')
    };

    if is_word(text[..range.start].chars().next_back()) && is_word(replacement.chars().next()) {
        replacement.insert(0, ' ');
    }

    if is_word(replacement.chars().next_back()) && is_word(text[range.end..].chars().next()) {
        replacement.push(' ');
    }

    Some(Fix {
        title: "Remove the parentheses".to_owned(),
        edits: vec![Edit { range, replacement }],
        is_safe: true,
    })
}

fn has_comment(file: &File, range: &Range<usize>) -> bool {
    file.tree()
        .comments
        .iter()
        .any(|comment| range.contains(&file.range(comment.span()).start))
}

fn unused(file: &File, name: NodeIndex) -> Vec<Fix> {
    let names = file.names();
    let text = &file.text()[file.node(name)];

    let Some(target) = names.target(name) else {
        return Vec::new();
    };

    let mut fixes = Vec::new();

    if let Target::Binding(index) = target
        && names.uses(target).is_empty()
        && let Some((title, edit)) = deletion(file, names.binding(index), text)
    {
        fixes.push(Fix {
            title,
            edits: vec![edit],
            is_safe: false,
        });
    }

    let replacement = format!("_{text}");

    if !text.starts_with('_') && !is_taken(file.tree(), names, &replacement) {
        fixes.push(Fix {
            title: format!("Rename to `{replacement}`"),

            edits: names
                .uses(target)
                .iter()
                .map(|used| used.node)
                .filter(|node| *node != name)
                .chain([name])
                .map(|node| Edit {
                    range: file.node(node),
                    replacement: replacement.clone(),
                })
                .collect(),

            is_safe: false,
        });
    }

    fixes
}

fn is_taken(tree: &Tree<'_>, names: &Names, text: &str) -> bool {
    names
        .bindings()
        .filter_map(|(_, binding)| binding.name)
        .chain(names.globals().map(|(_, global)| global.name))
        .any(|name| tree.text(name) == text.as_bytes())
}

fn deletion(file: &File, binding: &Binding, text: &str) -> Option<(String, Edit)> {
    let tree = file.tree();
    let range = file.node(binding.declaration);
    let title = format!("Remove `{text}`");

    let (bindings, values) = match tree.node(binding.declaration).kind() {
        NodeKind::Function { name: Some(_), .. } | NodeKind::Class { .. }
            if binding
                .name
                .is_some_and(|name| is_own_name(tree, binding.declaration, name)) =>
        {
            return Some((title, removal(file, range)));
        }

        NodeKind::Local {
            bindings, values, ..
        }
        | NodeKind::Constant {
            bindings, values, ..
        } => (bindings, values),

        _ => return None,
    };

    if bindings.len() != 1 || is_condition(file, &range) {
        return None;
    }

    match tree.list(values) {
        [] => Some((title, removal(file, range))),
        [value] if is_pure(tree, value.node) => Some((title, removal(file, range))),

        [value] => match tree.node(value.node).kind() {
            NodeKind::Call { callee, .. } if tree.text(callee) == b"require" => {
                Some((title, removal(file, range)))
            }

            NodeKind::Call { .. } | NodeKind::MethodCall { .. }
                if !tree.text(value.node).starts_with(b"(") =>
            {
                Some((
                    format!("Remove `{text}` and keep the call"),
                    Edit {
                        replacement: file.text()[file.node(value.node)].to_owned(),
                        range,
                    },
                ))
            }

            _ => None,
        },

        _ => None,
    }
}

fn is_own_name(tree: &Tree<'_>, declaration: NodeIndex, expected: NodeIndex) -> bool {
    match tree.node(declaration).kind() {
        NodeKind::Function { name, .. } => name == Some(expected),
        NodeKind::Class { name, .. } => name == expected,
        _ => false,
    }
}

fn is_condition(file: &File, range: &Range<usize>) -> bool {
    let before = file.text()[..range.start].trim_end();

    ["if", "elseif", "while"]
        .iter()
        .any(|keyword| before.ends_with(keyword))
}

fn is_pure(tree: &Tree<'_>, node: NodeIndex) -> bool {
    match tree.node(unwrap(tree, node)).kind() {
        NodeKind::Name { .. }
        | NodeKind::Number { .. }
        | NodeKind::String { .. }
        | NodeKind::Boolean { .. }
        | NodeKind::Nil { .. }
        | NodeKind::Function { .. } => true,

        NodeKind::Table { fields, .. } => tree.list(fields).iter().all(|field| {
            matches!(tree.node(field.node).kind(), NodeKind::TableField { key, value, .. }
                if key.is_none_or(|key| is_pure(tree, key)) && is_pure(tree, value))
        }),

        _ => false,
    }
}

fn removal(file: &File, mut range: Range<usize>) -> Edit {
    let text = file.text();
    let rest = &text[range.end..];

    if rest.trim_start().starts_with(';') {
        range.end += rest.len() - rest.trim_start().len() + 1;
    }

    let start = text[..range.start].rfind('\n').map_or(0, |end| end + 1);

    let end = text[range.end..]
        .find('\n')
        .map_or(text.len(), |end| range.end + end + 1);

    let is_alone =
        text[start..range.start].trim().is_empty() && text[range.end..end].trim().is_empty();

    Edit {
        range: if is_alone { start..end } else { range },
        replacement: String::new(),
    }
}
