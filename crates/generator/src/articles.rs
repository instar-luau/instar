use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, de::IgnoredAny};

use super::Error;

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Article {
    pub(crate) name: String,

    #[serde(rename = "type")]
    pub(crate) annotation: Option<String>,

    pub(crate) default: Option<IgnoredAny>,
    summary: Option<String>,
    description: Option<String>,
    deprecation_message: Option<String>,
    pub(crate) parameters: Option<Vec<Self>>,
    pub(crate) returns: Option<Vec<Self>>,

    #[serde(deserialize_with = "nullable")]
    pub(crate) tags: Vec<String>,

    #[serde(deserialize_with = "nullable")]
    pub(crate) properties: Vec<Self>,

    #[serde(deserialize_with = "nullable")]
    pub(crate) methods: Vec<Self>,

    #[serde(deserialize_with = "nullable")]
    pub(crate) events: Vec<Self>,

    #[serde(deserialize_with = "nullable")]
    pub(crate) callbacks: Vec<Self>,

    #[serde(deserialize_with = "nullable")]
    pub(crate) items: Vec<Self>,

    #[serde(deserialize_with = "nullable")]
    pub(crate) constructors: Vec<Self>,

    #[serde(deserialize_with = "nullable")]
    pub(crate) constants: Vec<Self>,

    #[serde(deserialize_with = "nullable")]
    pub(crate) functions: Vec<Self>,

    #[serde(rename = "math_operations", deserialize_with = "nullable")]
    pub(crate) operations: Vec<Operation>,
}

#[derive(Deserialize)]
pub(crate) struct Operation {
    #[serde(rename = "operation")]
    pub(crate) operator: String,

    #[serde(rename = "type_b")]
    pub(crate) operand: Option<String>,

    #[serde(rename = "return_type")]
    pub(crate) result: String,
}

impl Article {
    pub(crate) fn text(&self) -> &str {
        [&self.description, &self.summary]
            .into_iter()
            .flatten()
            .map(|text| text.trim())
            .find(|text| !text.is_empty())
            .unwrap_or_default()
    }

    pub(crate) fn member_name(&self) -> &str {
        self.name.rsplit(['.', ':']).next().unwrap_or_default()
    }

    pub(crate) fn member(&self, name: &str) -> Option<&Self> {
        [
            &self.properties,
            &self.methods,
            &self.events,
            &self.callbacks,
        ]
        .into_iter()
        .flatten()
        .find(|member| member.member_name() == name)
    }

    pub(crate) fn deprecation(&self, name: &str) -> Option<&str> {
        self.member(name)?
            .deprecation_message
            .as_deref()
            .map(str::trim)
            .filter(|message| !message.is_empty())
    }
}

pub(crate) fn read(texts: &BTreeMap<String, String>) -> Result<BTreeMap<&str, Article>, Error> {
    texts
        .iter()
        .map(|(path, text)| match yaml_serde::from_str(text) {
            Ok(article) => Ok((path.as_str(), article)),
            Err(error) => Err(Error::input(path, &error)),
        })
        .collect()
}

fn nullable<'de, Value: Default + Deserialize<'de>, Source: Deserializer<'de>>(
    source: Source,
) -> Result<Value, Source::Error> {
    Ok(Option::deserialize(source)?.unwrap_or_default())
}
