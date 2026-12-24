use std::{
    collections::{HashMap, HashSet},
    slice, str,
};

use instar_syntax::{File, string};
use serde::{Deserialize, Serialize};

use vermis::tree::{NodeIndex, NodeKind, Tree};

const VALUES: &[&str] = &[
    "_G",
    "_VERSION",
    "assert",
    "bit32",
    "buffer",
    "coroutine",
    "debug",
    "error",
    "gcinfo",
    "getfenv",
    "getmetatable",
    "ipairs",
    "math",
    "newproxy",
    "next",
    "os",
    "pairs",
    "pcall",
    "print",
    "rawequal",
    "rawget",
    "rawlen",
    "rawset",
    "require",
    "select",
    "setfenv",
    "setmetatable",
    "string",
    "table",
    "tonumber",
    "tostring",
    "type",
    "typeof",
    "unpack",
    "utf8",
    "vector",
    "xpcall",
];

const TYPES: &[&str] = &[
    "add",
    "any",
    "boolean",
    "buffer",
    "class",
    "concat",
    "div",
    "getmetatable",
    "idiv",
    "index",
    "keyof",
    "le",
    "len",
    "lt",
    "mod",
    "mul",
    "never",
    "nil",
    "number",
    "object",
    "pow",
    "rawget",
    "rawkeyof",
    "setmetatable",
    "string",
    "sub",
    "thread",
    "unknown",
    "unm",
    "vector",
];

/// Advice from a `@deprecated` attribute.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Deprecation {
    /// What to use instead.
    pub replacement: Option<String>,

    /// Why the function is deprecated.
    pub reason: Option<String>,
}

/// Names that every file can use without declaring them.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Symbols {
    values: HashMap<Box<str>, Option<Deprecation>>,
    types: HashSet<Box<str>>,
}

impl Default for Symbols {
    fn default() -> Self {
        Self {
            values: VALUES.iter().map(|&name| (name.into(), None)).collect(),
            types: TYPES.iter().map(|&name| name.into()).collect(),
        }
    }
}

impl Symbols {
    /// Adds a global.
    pub fn insert(&mut self, name: &str) {
        self.values.entry(name.into()).or_default();
    }

    /// Adds a type.
    pub fn insert_type(&mut self, name: &str) {
        self.types.insert(name.into());
    }

    /// Adds the globals and types that a definition file declares.
    pub fn declare(&mut self, file: &File) {
        let tree = file.tree();
        let text = |node| String::from_utf8_lossy(tree.text(node)).into();

        for node in tree.nodes() {
            match tree.node(node).kind() {
                NodeKind::Declaration { declaration, .. } => {
                    if let NodeKind::Binding { name, .. } = tree.node(declaration).kind() {
                        self.values.insert(text(name), None);
                    }
                }

                NodeKind::Function {
                    prefix: Some(prefix),
                    name: Some(name),
                    attributes,
                    ..
                } if tree.token(prefix).bytes(tree.source) == b"declare" => {
                    self.values
                        .insert(text(name), deprecation(tree, attributes));
                }

                NodeKind::Class { name, .. } | NodeKind::TypeAlias { name, .. } => {
                    self.types.insert(text(name));
                }

                _ => {}
            }
        }
    }

    /// Returns whether a global exists.
    #[must_use]
    pub fn has_value(&self, name: &[u8]) -> bool {
        str::from_utf8(name).is_ok_and(|name| self.values.contains_key(name))
    }

    /// Returns whether a type exists.
    #[must_use]
    pub fn has_type(&self, name: &[u8]) -> bool {
        str::from_utf8(name).is_ok_and(|name| self.types.contains(name))
    }

    pub(crate) fn deprecation(&self, name: &[u8]) -> Option<&Deprecation> {
        self.values.get(str::from_utf8(name).ok()?)?.as_ref()
    }
}

pub(crate) fn attribute(
    tree: &Tree<'_>,
    attributes: Option<NodeIndex>,
    expected: &[u8],
) -> Option<(NodeIndex, Option<NodeIndex>)> {
    let NodeKind::Attributes { attributes } = tree.node(attributes?).kind() else {
        return None;
    };

    tree.list(attributes)
        .iter()
        .flat_map(|entry| match tree.node(entry.node).kind() {
            NodeKind::AttributeGroup { attributes, .. } => tree.list(attributes),
            _ => slice::from_ref(entry),
        })
        .find_map(|entry| match tree.node(entry.node).kind() {
            NodeKind::Attribute { name, arguments }
                if tree.text(name).trim_prefix(b"@") == expected =>
            {
                Some((entry.node, arguments))
            }

            _ => None,
        })
}

pub(crate) fn deprecation(tree: &Tree<'_>, attributes: Option<NodeIndex>) -> Option<Deprecation> {
    let (_, arguments) = attribute(tree, attributes, b"deprecated")?;
    let mut deprecation = Deprecation::default();

    let Some(arguments) = arguments else {
        return Some(deprecation);
    };

    for field in tree.node(arguments).descendants() {
        if let NodeKind::TableField {
            opening: None,
            key: Some(key),
            value,
            ..
        } = tree.node(field).kind()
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
