use std::path::PathBuf;

use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Node {
    pub(crate) name: String,

    #[serde(rename = "className")]
    pub(crate) class: String,

    #[serde(default)]
    pub(crate) file_paths: Vec<PathBuf>,

    #[serde(default)]
    pub(crate) children: Vec<Self>,
}

impl Node {
    pub(crate) fn has_scripts(&self) -> bool {
        matches!(
            self.class.as_str(),
            "Script" | "LocalScript" | "ModuleScript"
        ) || self.children.iter().any(Self::has_scripts)
    }
}
