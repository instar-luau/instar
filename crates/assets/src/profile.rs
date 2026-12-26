use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use instar_lint::Symbols;
use instar_syntax::{File, string};
use instar_types::{Class, Deprecation, Enumeration, Restriction, Roblox};
use serde::Deserialize;
use vermis::tree::{NodeIndex, NodeKind, Tree};

use super::{Error, store::Stamp};

#[derive(Deserialize)]
struct Metadata {
    profiles: HashMap<String, Access>,
    enumerations: BTreeMap<String, Vec<String>>,
    palette: Vec<String>,
}

#[derive(Deserialize)]
struct Access {
    classes: Vec<Class>,

    #[serde(default)]
    deprecations: BTreeMap<String, BTreeMap<String, Advice>>,

    #[serde(default)]
    restrictions: Vec<Restriction>,
}

#[derive(Deserialize)]
struct Advice {
    replacement: Option<String>,
}

#[derive(Default)]
struct Members {
    parent: Option<Box<[u8]>>,
    names: HashSet<Box<[u8]>>,
}

type Hierarchy = HashMap<Box<[u8]>, Members>;

pub(crate) struct Profile {
    roblox: Arc<Roblox>,
    stamp: Option<Stamp>,
    classes: OnceLock<Hierarchy>,
    file: OnceLock<Option<PathBuf>>,
}

impl Profile {
    pub(crate) fn roblox(&self) -> &Arc<Roblox> {
        &self.roblox
    }

    pub(crate) fn file(&self, write: impl FnOnce(&str) -> Option<PathBuf>) -> Option<PathBuf> {
        self.file
            .get_or_init(|| write(&self.roblox.declarations))
            .clone()
    }

    pub(crate) fn stamp(&self) -> Option<Stamp> {
        self.stamp
    }

    pub(crate) fn symbols(&self) -> Symbols {
        let mut symbols = Symbols::default();
        symbols.declare(&self.declarations());
        symbols.insert("Enum");

        for name in ["Enum", "EnumItem", "Enumerations"] {
            symbols.insert_type(name);
        }

        symbols
    }

    pub(crate) fn is_service(&self, class: &str) -> bool {
        self.roblox
            .classes
            .iter()
            .any(|known| known.is_service && known.name == class)
    }

    pub(crate) fn has_member(&self, class: &str, name: &str) -> bool {
        let classes = self
            .classes
            .get_or_init(|| classes(self.declarations().tree()));

        let mut class = classes.get(class.as_bytes());

        for _ in 0..classes.len() {
            let Some(members) = class else {
                return false;
            };

            if members.names.contains(name.as_bytes()) {
                return true;
            }

            class = members
                .parent
                .as_ref()
                .and_then(|parent| classes.get(parent));
        }

        false
    }

    fn declarations(&self) -> File {
        File::new(Arc::clone(&self.roblox.declarations))
    }
}

pub(crate) fn parse(name: &str, text: &str, stamp: Option<Stamp>) -> Result<Profile, Error> {
    match serde_json::from_str(text) {
        Ok(roblox) => Ok(Profile {
            roblox: Arc::new(roblox),
            stamp,
            classes: OnceLock::new(),
            file: OnceLock::new(),
        }),

        Err(source) => Err(Error::Malformed {
            name: name.to_owned(),
            source,
        }),
    }
}

/// Checks that published files for a security level can be used.
///
/// # Errors
/// The files are malformed or do not fit together.
pub fn verify(level: &str, metadata: &str, declarations: &str) -> Result<(), Error> {
    condense(level, metadata, declarations).map(|_| ())
}

const HEADER: &str = "--!nocheck\n";

pub(crate) fn condense(level: &str, metadata: &str, declarations: &str) -> Result<String, Error> {
    let malformed = |source| Error::Malformed {
        name: "roblox/metadata.json".to_owned(),
        source,
    };

    let mut metadata: Metadata = serde_json::from_str(metadata).map_err(malformed)?;

    let access = metadata
        .profiles
        .remove(level)
        .ok_or_else(|| Error::Mismatch(format!("The security level `{level}` is missing.")))?;

    validate(declarations, &metadata.enumerations, &access)?;

    let roblox = Roblox {
        declarations: format!("{HEADER}{declarations}").into(),
        classes: access.classes,
        restrictions: access.restrictions,
        palette: metadata.palette,

        enumerations: metadata
            .enumerations
            .into_iter()
            .map(|(name, items)| Enumeration { name, items })
            .collect(),

        deprecations: access
            .deprecations
            .into_iter()
            .flat_map(|(owner, members)| {
                members
                    .into_iter()
                    .map(move |(member, advice)| Deprecation {
                        owner: owner.clone(),
                        member,
                        replacement: advice.replacement.unwrap_or_default(),
                    })
            })
            .collect(),
    };

    serde_json::to_string(&roblox).map_err(malformed)
}

fn validate(
    declarations: &str,
    enumerations: &BTreeMap<String, Vec<String>>,
    access: &Access,
) -> Result<(), Error> {
    let file = File::new(declarations);

    if let Some(error) = file.errors().next() {
        return Err(Error::Mismatch(error.message.into_owned()));
    }

    let tree = file.tree();

    for node in tree.nodes() {
        if let NodeKind::TypeName {
            namespace: Some(namespace),
            name,
            ..
        } = tree.node(node).kind()
            && tree.text(namespace) == b"Enum"
        {
            let name = String::from_utf8_lossy(tree.text(name));

            if !enumerations.contains_key(name.as_ref()) {
                return Err(Error::Mismatch(format!("Nothing describes `Enum.{name}`.")));
            }
        }
    }

    let classes = classes(tree);

    let properties = access.classes.iter().map(|class| {
        let names: Vec<_> = class
            .properties
            .iter()
            .map(|property| property.name.as_str())
            .collect();

        (class.name.as_str(), names)
    });

    let deprecations = access.deprecations.iter().map(|(owner, members)| {
        let names = members.keys().map(String::as_str).collect();

        (owner.as_str(), names)
    });

    let restrictions = access.restrictions.iter().map(|restriction| {
        let name = Some(restriction.member.as_str()).filter(|name| !name.is_empty());

        (restriction.owner.as_str(), name.into_iter().collect())
    });

    for (class, names) in properties.chain(deprecations).chain(restrictions) {
        let members = classes
            .get(class.as_bytes())
            .ok_or_else(|| Error::Mismatch(format!("Nothing declares `{class}`.")))?;

        if let Some(name) = names
            .iter()
            .find(|name| !members.names.contains(name.as_bytes()))
        {
            return Err(Error::Mismatch(format!(
                "Nothing declares `{class}.{name}`."
            )));
        }
    }

    Ok(())
}

fn classes(tree: &Tree<'_>) -> Hierarchy {
    let mut classes = Hierarchy::new();

    for node in tree.nodes() {
        let NodeKind::Class {
            name,
            extends,
            members,
            ..
        } = tree.node(node).kind()
        else {
            continue;
        };

        let parent = extends.and_then(|extends| match tree.node(extends).kind() {
            NodeKind::Extends { superclass, .. } => Some(tree.text(superclass).into()),
            _ => None,
        });

        let names = tree
            .list(members)
            .iter()
            .filter_map(|member| member_name(tree, member.node))
            .collect();

        classes.insert(tree.text(name).into(), Members { parent, names });
    }

    classes
}

fn member_name(tree: &Tree<'_>, member: NodeIndex) -> Option<Box<[u8]>> {
    match tree.node(member).kind() {
        NodeKind::Function { name, .. } => Some(tree.text(name?).into()),

        NodeKind::TypeField { key, .. } => Some(
            string(tree, key)
                .map_or_else(|| tree.text(key).into(), |name| name.into_owned().into()),
        ),

        _ => None,
    }
}
