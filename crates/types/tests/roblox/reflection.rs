use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use instar_project::{Classes, Security};
use instar_types::{Assets, Class, Deprecation, Enumeration, Restriction, Roblox};
use serde::Deserialize;

#[derive(Deserialize)]
struct Metadata {
    classes: Vec<Class>,
    restrictions: Vec<Restriction>,
}

pub(crate) struct Reflection(Arc<Roblox>);

impl Reflection {
    pub(crate) fn new() -> Result<Self, Box<dyn Error>> {
        let metadata: Metadata =
            serde_json::from_str(&fs::read_to_string("tests/fixtures/roblox.json")?)?;

        let enumeration = |name: &str, items: &[&str]| Enumeration {
            name: name.to_owned(),
            items: items.iter().map(|item| (*item).to_owned()).collect(),
        };

        Ok(Self(Arc::new(Roblox {
            declarations: fs::read_to_string("tests/fixtures/roblox.d.luau")?.into(),
            classes: metadata.classes,

            enumerations: vec![
                enumeration("Material", &["Grass", "Sand"]),
                enumeration("Shape", &["Ball", "Block"]),
            ],

            deprecations: [
                ("x", "X"),
                ("y", "Y"),
                ("z", "Z"),
                ("magnitude", "Magnitude"),
            ]
            .map(|(member, replacement)| Deprecation {
                owner: "Vector3".to_owned(),
                member: member.to_owned(),
                replacement: replacement.to_owned(),
            })
            .into(),
            restrictions: metadata.restrictions,
            palette: Vec::new(),
        })))
    }
}

impl Classes for Reflection {
    fn is_service(&self, class: &str) -> bool {
        self.0
            .classes
            .iter()
            .any(|known| known.is_service && known.name == class)
    }

    fn has_member(&self, class: &str, name: &str) -> bool {
        matches!(name, "Name" | "Parent" | "Secret")
            || (class == "DataModel" && matches!(name, "Workspace" | "workspace" | "PlaceId"))
    }
}

impl Assets for Reflection {
    fn roblox(&self, _security: Security) -> Result<Arc<Roblox>, Box<dyn Error + Send + Sync>> {
        Ok(Arc::clone(&self.0))
    }

    fn declarations(&self, _security: Security) -> Option<PathBuf> {
        Path::new("tests/fixtures/roblox.d.luau")
            .canonicalize()
            .ok()
    }
}
