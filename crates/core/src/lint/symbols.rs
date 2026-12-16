use std::{
    collections::{BTreeMap, BTreeSet},
    slice,
};

use serde::{Deserialize, Serialize};
use vermis::tree::{NodeIndex, NodeKind, Tree};

use crate::{
    lint::{Error, syntax::parse},
    syntax::literal::string,
};

/// Value and type names supplied by the selected declaration environment.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Symbols {
    /// Declared global values.
    pub globals: BTreeSet<String>,

    /// Declared type names.
    pub types: BTreeSet<String>,

    /// Declared global functions marked `@deprecated`.
    pub deprecated: BTreeMap<String, Deprecation>,
}

/// Details from a `@deprecated` attribute.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Deprecation {
    /// Suggested replacement from the `use` field.
    pub replacement: Option<String>,

    /// Explanation from the `reason` field.
    pub reason: Option<String>,
}

impl Symbols {
    /// Collect names from a declaration source.
    ///
    /// # Errors
    /// Returns malformed declaration syntax.
    pub fn declare(&mut self, source: &str) -> Result<(), Error> {
        let tree = parse(source)?;

        let name = |node| String::from_utf8_lossy(tree.text(node)).into_owned();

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
