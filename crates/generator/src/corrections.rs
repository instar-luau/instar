use std::collections::{BTreeMap, HashSet};

use serde::Deserialize;

use super::{
    Error,
    api::{Class, Kind, Member, Parameter},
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

    members: BTreeMap<String, BTreeMap<String, Correction>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Exclusions {
    pub(crate) types: HashSet<String>,
    pub(crate) sections: HashSet<String>,
    pub(crate) globals: HashSet<String>,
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
        for (class, corrections) in &self.members {
            for name in corrections.keys() {
                let is_used = classes.iter().any(|known| {
                    known.name == *class && known.members.iter().any(|member| member.name == *name)
                });

                if !is_used {
                    tracing::warn!(class, name, "This correction applies to nothing.");
                }
            }
        }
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
