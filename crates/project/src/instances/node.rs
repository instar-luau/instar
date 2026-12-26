use std::path::PathBuf;

use serde::{Deserialize, Deserializer, de::IgnoredAny};

/// Where a `Script` says that it runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Context {
    Server,
    Client,
    Plugin,
}

#[derive(Default, Deserialize)]
pub(crate) struct Properties {
    #[serde(default, rename = "RunContext", deserialize_with = "context")]
    pub(crate) context: Option<Context>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Name(String),

    Number {
        #[serde(rename = "Enum")]
        value: u32,
    },

    Other(IgnoredAny),
}

fn context<'de, Source: Deserializer<'de>>(
    source: Source,
) -> Result<Option<Context>, Source::Error> {
    Ok(match Written::deserialize(source)? {
        Written::Name(name) => match name.as_str() {
            "Server" => Some(Context::Server),
            "Client" => Some(Context::Client),
            "Plugin" => Some(Context::Plugin),
            _ => None,
        },

        Written::Number { value } => match value {
            1 => Some(Context::Server),
            2 => Some(Context::Client),
            3 => Some(Context::Plugin),
            _ => None,
        },

        Written::Other(_) => None,
    })
}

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

    #[serde(skip)]
    pub(crate) context: Option<Context>,
}

impl Node {
    pub(crate) fn has_scripts(&self) -> bool {
        matches!(
            self.class.as_str(),
            "Script" | "LocalScript" | "ModuleScript"
        ) || self.children.iter().any(Self::has_scripts)
    }
}
