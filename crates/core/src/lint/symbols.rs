use std::{
    collections::{BTreeMap, BTreeSet},
    slice,
};

use vermis::tree::{NodeIndex, NodeKind, Tree};

use crate::{
    lint::{Error, syntax::parse},
    syntax::{bindings::text, literal::string},
};

/// Names visible without a declaration in the current file.
#[derive(Clone, Debug, Default)]
pub struct Symbols {
    /// Globals exempt from unknown-name checks.
    pub globals: BTreeSet<String>,

    /// Recognized types beyond Luau primitives.
    pub types: BTreeSet<String>,

    /// Global functions checked by `DeprecatedApi`.
    pub deprecated: BTreeMap<String, Deprecation>,
}

/// Advice from a `@deprecated` declaration.
#[derive(Clone, Debug, Default)]
pub struct Deprecation {
    /// Alternative from `use`.
    pub replacement: Option<String>,

    /// Explanation from `reason`.
    pub reason: Option<String>,
}

impl Symbols {
    /// Collect globals, types and deprecations from declarations.
    ///
    /// # Errors
    /// Invalid declaration syntax.
    pub fn declare(&mut self, source: &str) -> Result<(), Error> {
        let tree = parse(source)?;
        let name = |node| text(&tree, node);

        for node in &tree.nodes {
            match &node.kind {
                NodeKind::Declaration { declaration, .. } => {
                    if let NodeKind::Binding { name: binding, .. } = tree.node(*declaration).kind {
                        self.globals.insert(name(binding));
                    }
                }

                NodeKind::Function {
                    attributes,
                    name: Some(binding),
                    prefix: Some(prefix),
                    body: None,
                    ..
                } if tree.token(*prefix).bytes(tree.source) == b"declare" => {
                    self.globals.insert(name(*binding));

                    if let Some(deprecation) = deprecation(&tree, *attributes) {
                        self.deprecated.insert(name(*binding), deprecation);
                    }
                }

                NodeKind::Class { name: binding, .. }
                | NodeKind::TypeAlias { name: binding, .. } => {
                    self.types.insert(name(*binding));
                }

                _ => {}
            }
        }

        Ok(())
    }
}

pub(crate) fn deprecation(tree: &Tree<'_>, attributes: Option<NodeIndex>) -> Option<Deprecation> {
    let NodeKind::Attributes { attributes } = &tree.node(attributes?).kind else {
        return None;
    };

    let attribute = tree
        .list(attributes)
        .iter()
        .flat_map(|entry| match &tree.node(entry.node).kind {
            NodeKind::AttributeGroup { attributes, .. } => tree.list(attributes),
            _ => slice::from_ref(entry),
        })
        .find_map(|entry| match tree.node(entry.node).kind {
            NodeKind::Attribute { name, arguments }
                if matches!(tree.text(name), b"@deprecated" | b"deprecated") =>
            {
                Some(arguments)
            }

            _ => None,
        })?;

    let mut deprecation = Deprecation::default();

    let fields = attribute
        .and_then(|arguments| match &tree.node(arguments).kind {
            NodeKind::Arguments { values, .. } => tree.list(values).first(),
            _ => None,
        })
        .and_then(|value| match &tree.node(value.node).kind {
            NodeKind::Table { fields, .. } => Some(tree.list(fields)),
            _ => None,
        })
        .unwrap_or_default();

    for field in fields {
        if let NodeKind::TableField {
            opening: None,
            key: Some(key),
            value,
            ..
        } = tree.node(field.node).kind
            && let Some(text) = string(tree, value)
        {
            let text = Some(String::from_utf8_lossy(&text).into_owned());

            match tree.text(key) {
                b"use" => deprecation.replacement = text,
                b"reason" => deprecation.reason = text,
                _ => {}
            }
        }
    }

    Some(deprecation)
}
