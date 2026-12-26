use std::collections::{BTreeMap, HashSet};

use instar_types::Restriction;
use serde::Deserialize;

use super::{
    Error,
    api::{Class, Kind, Member, Parameter, Privilege},
    blocks::Block,
    metadata::Deprecations,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Corrections {
    types: BTreeMap<String, String>,

    pub(crate) exclusions: Exclusions,

    pub(crate) exports: HashSet<String>,

    /// Data types whose properties scripts may change.
    pub(crate) writable: HashSet<String>,

    pub(crate) deprecations: Deprecations,

    sides: Sides,

    members: BTreeMap<String, BTreeMap<String, Correction>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Exclusions {
    pub(crate) types: HashSet<String>,
    pub(crate) sections: HashSet<String>,
    pub(crate) globals: HashSet<String>,
}

/// Classes and members that only work on one side of a running game.
///
/// An empty list stands for the whole class.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sides {
    client: BTreeMap<String, Vec<String>>,
    server: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Correction {
    r#type: Option<String>,

    #[serde(default)]
    parameters: BTreeMap<String, String>,

    returns: Option<Vec<String>>,
}

impl Corrections {
    pub(crate) fn new() -> Result<Self, Error> {
        serde_json::from_str(include_str!("../data/corrections.json"))
            .map_err(|error| Error::input("corrections.json", &error))
    }

    /// Returns whether a handwritten declaration adds to one of Roblox instead of standing alone.
    pub(crate) fn is_extension(&self, block: &Block) -> bool {
        let is_whole = block.is_type && self.exclusions.types.contains(&block.name);

        !is_whole && !block.members.is_empty()
    }

    pub(crate) fn annotation(&self, name: &str) -> String {
        self.types
            .get(name)
            .map_or_else(|| name.to_owned(), Clone::clone)
    }

    pub(crate) fn review(&self, classes: &[&Class]) {
        let corrected = self.members.iter().flat_map(|(class, members)| {
            members
                .keys()
                .map(move |name| (class.as_str(), name.as_str()))
        });

        let restricted = self
            .restricted()
            .map(|(_, class, name)| (class, name))
            .filter(|(_, name)| !name.is_empty());

        for (class, name) in corrected.chain(restricted) {
            let is_used = classes.iter().any(|known| {
                known.name == class && known.members.iter().any(|member| member.name == name)
            });

            if !is_used {
                tracing::warn!(class, name, "This correction applies to nothing.");
            }
        }
    }

    /// Returns what only works on one side, of what a script with some privilege sees.
    pub(crate) fn restrictions(&self, classes: &[Class], privilege: Privilege) -> Vec<Restriction> {
        let is_visible = |owner: &str, name: &str| {
            !self.exclusions.types.contains(owner)
                && classes.iter().any(|class| {
                    class.name == owner
                        && (name.is_empty()
                            || class.members.iter().any(|member| {
                                member.name == name && member.access.is_any(privilege)
                            }))
                })
        };

        self.restricted()
            .filter(|(_, owner, member)| is_visible(owner, member))
            .map(|(is_client, owner, member)| Restriction {
                owner: owner.to_owned(),
                member: member.to_owned(),
                is_client,
            })
            .collect()
    }

    /// Returns what only works on one side. An empty member stands for the whole class.
    fn restricted(&self) -> impl Iterator<Item = (bool, &str, &str)> {
        [(true, &self.sides.client), (false, &self.sides.server)]
            .into_iter()
            .flat_map(|(is_client, owners)| {
                owners.iter().flat_map(move |(owner, members)| {
                    let class = members.is_empty().then_some("");

                    class
                        .into_iter()
                        .chain(members.iter().map(String::as_str))
                        .map(move |member| (is_client, owner.as_str(), member))
                })
            })
    }

    pub(crate) fn apply(&self, class: &str, member: &mut Member) {
        let Some(correction) = self
            .members
            .get(class)
            .and_then(|members| members.get(&member.name))
        else {
            return;
        };

        let correct = |parameters: &mut [Parameter]| {
            for parameter in parameters {
                if let Some(annotation) = correction.parameters.get(&parameter.name) {
                    parameter.annotation.clone_from(annotation);
                }
            }
        };

        match &mut member.kind {
            Kind::Property(annotation) => {
                if let Some(corrected) = &correction.r#type {
                    annotation.clone_from(corrected);
                }
            }

            Kind::Function(signature) | Kind::Callback(signature) => {
                correct(&mut signature.parameters);

                if let Some(returns) = &correction.returns {
                    signature.returns.clone_from(returns);
                }
            }

            Kind::Event(parameters) => correct(parameters),
        }
    }
}
