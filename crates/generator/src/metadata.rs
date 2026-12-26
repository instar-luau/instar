use std::collections::BTreeMap;

use instar_types::{Class, Restriction};
use serde::{Deserialize, Serialize};

pub(crate) type Deprecations = BTreeMap<String, BTreeMap<String, Advice>>;

#[derive(Serialize)]
pub(crate) struct Metadata {
    pub(crate) profiles: BTreeMap<&'static str, Profile>,
    pub(crate) enumerations: BTreeMap<String, Vec<String>>,
    pub(crate) palette: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct Profile {
    pub(crate) classes: Vec<Class>,
    pub(crate) deprecations: Deprecations,
    pub(crate) restrictions: Vec<Restriction>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Advice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) replacement: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reason: Option<String>,
}
