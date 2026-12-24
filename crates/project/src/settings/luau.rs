use std::path::Path;

use instar_syntax::Mode;
use jsonc_parser::ParseOptions;
use serde::{Deserialize, de::IgnoredAny};
use serde_json::{Map, Value};

use super::{Aliases, choice::Choice};
use crate::{Origin, Problem};

/// Runs a `.config.luau` file and returns the table that it returns.
pub type Evaluate = fn(name: &str, text: &str) -> Result<Value, String>;

const FIELDS: [(&str, &str); 6] = [
    ("languagemode", "languageMode"),
    ("lint", "lint"),
    ("linterrors", "lintErrors"),
    ("typeerrors", "typeErrors"),
    ("globals", "globals"),
    ("aliases", "aliases"),
];

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Luau {
    #[serde(rename = "languageMode")]
    pub(crate) mode: Option<Choice<Mode>>,

    #[serde(rename = "typeErrors")]
    pub(crate) has_type_errors: Option<bool>,

    pub(crate) globals: Vec<String>,
    pub(crate) aliases: Aliases,

    #[serde(rename = "lint")]
    _rules: Option<IgnoredAny>,

    #[serde(rename = "lintErrors")]
    _has_lint_errors: Option<IgnoredAny>,
}

impl Luau {
    pub(crate) fn parse(path: &Path, text: &str) -> Result<Self, Problem> {
        jsonc_parser::parse_to_serde_value(text, &ParseOptions::default()).map_err(|error| {
            Problem {
                origin: Origin::Luau,
                path: Some(path.to_owned()),
                range: error.range().start..error.range().end,
                message: error.kind().to_string(),
            }
        })
    }

    pub(crate) fn evaluate(path: &Path, text: &str, evaluate: Evaluate) -> Result<Self, Problem> {
        evaluate(&path.to_string_lossy(), text)
            .and_then(|mut value| {
                let Some(mut table) = value.get_mut("luau").map(Value::take) else {
                    return Ok(Self::default());
                };

                let fields = FIELDS
                    .iter()
                    .filter_map(|(name, field)| {
                        Some(((*field).to_owned(), table.get_mut(name)?.take()))
                    })
                    .filter(|(_, value)| !value.as_object().is_some_and(Map::is_empty))
                    .collect::<Map<_, _>>();

                serde_json::from_value(fields.into()).map_err(|error| error.to_string())
            })
            .map_err(|message| Problem {
                origin: Origin::Luau,
                path: Some(path.to_owned()),
                range: 0..0,
                message,
            })
    }
}
