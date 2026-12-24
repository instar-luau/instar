use std::{ops::Range, str};

use instar_syntax::{Access, BindingIndex, BindingKind, File, Names, Target, string};

use vermis::{
    token::TokenKind,
    tree::{NodeIndex, NodeKind, Tree},
};

#[derive(Clone, Debug)]
pub(crate) struct Reference {
    pub(crate) range: Range<usize>,

    pub(crate) node: NodeIndex,

    pub(crate) route: Option<Route>,
}

#[derive(Clone, Debug)]
pub(crate) enum Route {
    Path(String),

    Instance(Vec<Step>),
}

#[derive(Clone, Debug)]
pub(crate) enum Step {
    Game,
    Workspace,
    Script,
    Parent,

    Member(String),

    Child(String),

    Descendant(String),

    Ancestor(String),

    Service(String),
}

pub(crate) fn references(file: &File) -> Vec<Reference> {
    let tree = file.tree();
    let names = file.names();
    let mut references = Vec::new();
    let mut hidden = usize::MAX;

    for node in tree.nodes().rev() {
        if node.get() >= hidden {
            continue;
        }

        hidden = usize::MAX;

        match tree.node(node).kind() {
            NodeKind::Assertion { .. } => {
                hidden = tree
                    .node(node)
                    .descendants()
                    .next()
                    .map_or(usize::MAX, NodeIndex::get);
            }

            NodeKind::Call { callee, arguments } if is_global(tree, names, callee, "require") => {
                if let Some(argument) = arguments_of(tree, arguments).first() {
                    references.push(Reference {
                        range: file.node(*argument),
                        node: *argument,
                        route: route(tree, names, *argument),
                    });
                }
            }

            _ => {}
        }
    }

    references.reverse();

    references
}

pub(crate) fn is_global(tree: &Tree<'_>, names: &Names, node: NodeIndex, name: &str) -> bool {
    tree.text(node) == name.as_bytes() && matches!(names.target(node), Some(Target::Global(_)))
}

pub(crate) fn arguments_of(tree: &Tree<'_>, node: NodeIndex) -> Vec<NodeIndex> {
    match tree.node(node).kind() {
        NodeKind::Arguments { values, .. } => {
            tree.list(values).iter().map(|entry| entry.node).collect()
        }

        _ => vec![node],
    }
}

fn text(tree: &Tree<'_>, node: NodeIndex) -> Option<String> {
    let NodeKind::String { token } = tree.node(node).kind() else {
        return None;
    };

    if !matches!(
        tree.token(token).kind,
        TokenKind::QuotedString | TokenKind::RawString
    ) {
        return None;
    }

    String::from_utf8(string(tree, node)?.into_owned()).ok()
}

pub(crate) fn value(names: &Names, index: BindingIndex) -> Option<NodeIndex> {
    let binding = names.binding(index);

    let is_fixed = binding.kind == BindingKind::Variable
        && !names
            .uses(Target::Binding(index))
            .iter()
            .any(|used| used.access == Access::Write);

    binding.value.filter(|_| is_fixed)
}

pub(crate) fn route(tree: &Tree<'_>, names: &Names, node: NodeIndex) -> Option<Route> {
    if let Some(path) = text(tree, node) {
        return Some(Route::Path(path));
    }

    match tree.node(node).kind() {
        NodeKind::Group { expression, .. } | NodeKind::TypeOf { expression, .. } => {
            route(tree, names, expression)
        }

        NodeKind::TypeGroup { annotation, .. } | NodeKind::Assertion { annotation, .. } => {
            route(tree, names, annotation)
        }

        NodeKind::Name { .. } => match names.target(node)? {
            Target::Binding(index) => route(tree, names, value(names, index)?),

            Target::Global(_) => Some(Route::Instance(vec![match tree.text(node) {
                b"game" => Step::Game,
                b"workspace" => Step::Workspace,
                b"script" => Step::Script,
                _ => return None,
            }])),
        },

        NodeKind::Field { receiver, name, .. } => {
            let name = str::from_utf8(tree.text(name)).ok()?;

            follow(tree, names, receiver, member(name.to_owned()))
        }

        NodeKind::Index { receiver, key, .. } => {
            let name = text(tree, key)?;

            follow(tree, names, receiver, member(name))
        }

        NodeKind::MethodCall {
            receiver,
            method,
            arguments,
            ..
        } => {
            let arguments = arguments_of(tree, arguments);
            let name = text(tree, *arguments.first()?)?;

            let step = match (tree.text(method), arguments.as_slice()) {
                (b"GetService", [_]) => Step::Service(name),
                (b"FindFirstAncestor", [_]) => Step::Ancestor(name),

                (b"FindFirstChild", [_, is_recursive]) if tree.text(*is_recursive) == b"true" => {
                    Step::Descendant(name)
                }

                (b"WaitForChild" | b"FindFirstChild", [_] | [_, _]) => Step::Child(name),
                _ => return None,
            };

            follow(tree, names, receiver, step)
        }

        _ => None,
    }
}

fn member(name: String) -> Step {
    if name == "Parent" {
        Step::Parent
    } else {
        Step::Member(name)
    }
}

fn follow(tree: &Tree<'_>, names: &Names, receiver: NodeIndex, step: Step) -> Option<Route> {
    match route(tree, names, receiver)? {
        Route::Instance(mut steps) => {
            steps.push(step);

            Some(Route::Instance(steps))
        }

        Route::Path(_) => None,
    }
}
