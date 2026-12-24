use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
    ops::Range,
    sync::Arc,
};

use instar_types::CUSTOM;
use serde::Deserialize;
use serde_json::value::RawValue;

use super::Error;

/// Description of a symbol, in Markdown.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Documentation {
    /// What the symbol is for.
    #[serde(rename = "documentation")]
    pub text: String,

    /// Parameters of a function, in order.
    #[serde(rename = "params")]
    pub parameters: Vec<Parameter>,

    /// Symbols that document what a function returns, in order.
    pub returns: Vec<String>,

    /// Symbols that document the overloads of a function, by signature.
    pub overloads: BTreeMap<String, String>,
}

/// Documented parameter of a function.
#[derive(Clone, Debug, Deserialize)]
pub struct Parameter {
    /// Name of the parameter.
    pub name: String,

    /// Symbol that documents the parameter.
    #[serde(rename = "documentation")]
    pub symbol: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    Text(String),
    Full(Documentation),
}

pub(crate) struct Catalog {
    name: String,
    text: Arc<str>,
    entries: HashMap<String, Range<usize>>,
}

impl Catalog {
    pub(crate) fn new(name: impl Into<String>, text: Arc<str>) -> Result<Self, Error> {
        let name = name.into();

        let entries: HashMap<String, &RawValue> = match serde_json::from_str(&text) {
            Ok(entries) => entries,
            Err(source) => return Err(Error::Malformed { name, source }),
        };

        let entries = entries
            .into_iter()
            .map(|(symbol, value)| {
                let value = value.get();
                let start = value.as_ptr().addr() - text.as_ptr().addr();

                (symbol, start..start + value.len())
            })
            .collect();

        Ok(Self {
            name,
            text,
            entries,
        })
    }

    pub(crate) fn custom(name: String, text: Arc<str>) -> Result<Self, Error> {
        let catalog = Self::new(name, text)?;

        Ok(Self {
            entries: catalog
                .entries
                .into_iter()
                .map(|(symbol, range)| (local(&symbol).into_owned(), range))
                .collect(),
            ..catalog
        })
    }

    pub(crate) fn get(&self, symbol: &str) -> Result<Option<Documentation>, Error> {
        let Some(range) = self.entries.get(symbol) else {
            return Ok(None);
        };

        match serde_json::from_str(&self.text[range.clone()]) {
            Ok(Entry::Full(documentation)) => Ok(Some(documentation)),

            Ok(Entry::Text(text)) => Ok(Some(Documentation {
                text,
                ..Documentation::default()
            })),

            Err(source) => Err(Error::Malformed {
                name: format!("{} at {symbol}", self.name),
                source,
            }),
        }
    }
}

pub(crate) fn local(symbol: &str) -> Cow<'_, str> {
    match symbol.split_once('/') {
        Some((package, name)) if !matches!(package, "@luau" | "@roblox") => {
            format!("{CUSTOM}/{name}").into()
        }

        _ => symbol.into(),
    }
}
