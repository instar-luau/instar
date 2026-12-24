use std::collections::{BTreeSet, HashMap, HashSet};

use instar_syntax::File;

use vermis::tree::{NodeIndex, NodeKind, Tree};

use super::Error;

const PRIMITIVES: &[&str] = &[
    "any", "boolean", "buffer", "never", "nil", "number", "string", "thread", "unknown", "vector",
];

pub(crate) struct Block {
    pub(crate) name: String,
    pub(crate) is_type: bool,
    pub(crate) text: String,

    dependencies: Vec<String>,
}

pub(crate) fn split(name: &str, text: &str) -> Result<Vec<Block>, Error> {
    let file = parse(name, text)?;
    let tree = file.tree();
    let text = |node| String::from_utf8_lossy(tree.text(node)).into_owned();

    let NodeKind::Root { block, .. } = tree.node(tree.root()).kind() else {
        return Ok(Vec::new());
    };

    let NodeKind::Block { statements } = tree.node(block).kind() else {
        return Ok(Vec::new());
    };

    tree.list(statements)
        .iter()
        .map(|entry| {
            let (declared, is_type, generics, extends) =
                match tree.node(declaration(tree, entry.node)).kind() {
                    NodeKind::TypeAlias { name, generics, .. } => (name, true, generics, None),
                    NodeKind::Class { name, extends, .. } => (name, true, None, extends),
                    NodeKind::Binding { name, .. } => (name, false, None, None),

                    NodeKind::Function {
                        name: Some(name),
                        generics,
                        ..
                    } => (name, false, generics, None),

                    _ => {
                        return Err(Error::input(
                            name,
                            &format!("`{}` declares nothing.", text(entry.node)),
                        ));
                    }
                };

            let mut dependencies: Vec<_> = generics
                .into_iter()
                .flat_map(|generics| defaults(tree, generics))
                .map(text)
                .filter(|name| instar_syntax::is_name(name) && !PRIMITIVES.contains(&name.as_str()))
                .collect();

            if let Some(extends) = extends
                && let NodeKind::Extends { superclass, .. } = tree.node(extends).kind()
            {
                dependencies.push(text(superclass));
            }

            Ok(Block {
                name: text(declared),
                is_type,
                text: text(entry.node),
                dependencies,
            })
        })
        .collect()
}

pub(crate) fn members(
    name: &str,
    text: &str,
) -> Result<HashMap<String, Vec<(String, String)>>, Error> {
    let file = parse(name, text)?;
    let tree = file.tree();
    let text = |node| String::from_utf8_lossy(tree.text(node)).into_owned();

    let classes = tree
        .nodes()
        .filter_map(|node| match tree.node(node).kind() {
            NodeKind::Class { name, members, .. } => Some((name, members)),
            _ => None,
        });

    Ok(classes
        .map(|(name, members)| {
            let members = tree
                .list(members)
                .iter()
                .filter_map(|member| match tree.node(member.node).kind() {
                    NodeKind::Function {
                        name: Some(name), ..
                    }
                    | NodeKind::TypeField { key: name, .. } => {
                        Some((text(name), text(member.node)))
                    }

                    _ => None,
                })
                .collect();

            (text(name), members)
        })
        .collect())
}

pub(crate) fn join(mut blocks: Vec<Block>) -> Result<String, Error> {
    let mut finished = HashSet::new();
    let mut output = String::new();

    while !blocks.is_empty() {
        let count = blocks.len();

        blocks.retain(|block| {
            if block
                .dependencies
                .iter()
                .any(|name| !finished.contains(name))
            {
                return true;
            }

            output.push_str(&block.text);
            output.push_str("\n\n");

            if block.is_type {
                finished.insert(block.name.clone());
            }

            false
        });

        if blocks.len() == count {
            let missing: BTreeSet<_> = blocks
                .iter()
                .flat_map(|block| &block.dependencies)
                .filter(|name| !finished.contains(*name))
                .map(|name| format!("`{name}`"))
                .collect();

            return Err(Error::Mismatch(format!(
                "These types are missing or need each other: {}.",
                Vec::from_iter(missing).join(", ")
            )));
        }
    }

    Ok(output)
}

fn parse(name: &str, text: &str) -> Result<File, Error> {
    let file = File::new(text);
    let error = file.errors().next();

    match error {
        Some(error) => Err(Error::input(
            name,
            &format!(
                "{} It is at `{}`.",
                error.message,
                text[error.range.start..].lines().next().unwrap_or_default()
            ),
        )),

        None => Ok(file),
    }
}

fn declaration(tree: &Tree<'_>, mut node: NodeIndex) -> NodeIndex {
    while let NodeKind::Export { declaration, .. } | NodeKind::Declaration { declaration, .. } =
        tree.node(node).kind()
    {
        node = declaration;
    }

    node
}

fn defaults(tree: &Tree<'_>, generics: NodeIndex) -> Vec<NodeIndex> {
    let NodeKind::Generics { parameters, .. } = tree.node(generics).kind() else {
        return Vec::new();
    };

    tree.list(parameters)
        .iter()
        .filter_map(|parameter| match tree.node(parameter.node).kind() {
            NodeKind::Generic { default, .. } => default,
            _ => None,
        })
        .collect()
}
