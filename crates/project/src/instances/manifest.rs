use std::{collections::BTreeMap, fmt, ops::Range, path::PathBuf};

use jsonc_parser::ParseOptions;

use serde::{
    Deserialize, Deserializer,
    de::{DeserializeOwned, IgnoredAny, MapAccess, Visitor},
};

use super::{
    node::{Node, Properties},
    rules::Kind,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Manifest {
    pub(crate) name: Option<String>,
    pub(crate) tree: Entry,

    #[serde(rename = "emitLegacyScripts")]
    pub(crate) has_legacy_scripts: Option<bool>,

    #[serde(default, rename = "globIgnorePaths")]
    pub(crate) ignored: Vec<String>,

    #[serde(default, rename = "syncRules")]
    pub(crate) conversions: Vec<Conversion>,
}

#[derive(Deserialize)]
pub(crate) struct Conversion {
    pub(crate) pattern: String,
    pub(crate) exclude: Option<String>,

    #[serde(rename = "use")]
    pub(crate) kind: Kind,

    pub(crate) suffix: Option<String>,
}

#[derive(Default)]
pub(crate) struct Entry {
    pub(crate) class: Option<String>,
    pub(crate) target: Option<Target>,
    pub(crate) children: BTreeMap<String, Self>,
    pub(crate) properties: Properties,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum Target {
    Required(PathBuf),
    Optional { optional: PathBuf },
}

impl<'de> Deserialize<'de> for Entry {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        source.deserialize_map(Fields)
    }
}

struct Fields;

impl<'de> Visitor<'de> for Fields {
    type Value = Entry;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an instance")
    }

    fn visit_map<Access: MapAccess<'de>>(
        self,
        mut fields: Access,
    ) -> Result<Self::Value, Access::Error> {
        let mut entry = Entry::default();

        while let Some(name) = fields.next_key::<String>()? {
            match name.as_str() {
                "$className" => entry.class = fields.next_value()?,
                "$path" => entry.target = fields.next_value()?,
                "$properties" => entry.properties = fields.next_value()?,

                _ if name.starts_with('$') => {
                    fields.next_value::<IgnoredAny>()?;
                }

                _ => {
                    entry.children.insert(name, fields.next_value()?);
                }
            }
        }

        Ok(entry)
    }
}

#[derive(Deserialize)]
pub(crate) struct Metadata {
    #[serde(rename = "className")]
    pub(crate) class: Option<String>,

    #[serde(default)]
    pub(crate) properties: Properties,
}

#[derive(Deserialize)]
pub(crate) struct Model {
    #[serde(alias = "Name")]
    name: Option<String>,

    #[serde(rename = "className", alias = "ClassName")]
    class: String,

    #[serde(default, alias = "Children")]
    children: Vec<Self>,
}

impl From<Model> for Node {
    fn from(model: Model) -> Self {
        let mut node = Self {
            name: model.name.unwrap_or_else(|| model.class.clone()),
            class: model.class,
            ..Self::default()
        };

        for child in model.children {
            node.children.push(child.into());
        }

        node
    }
}

pub(crate) struct Malformed {
    pub(crate) range: Range<usize>,
    pub(crate) message: String,
}

pub(crate) fn decode<Contents: DeserializeOwned>(text: &str) -> Result<Contents, Malformed> {
    jsonc_parser::parse_to_serde_value(text, &ParseOptions::default()).map_err(|error| Malformed {
        range: error.range().start..error.range().end,
        message: error.kind().to_string(),
    })
}
