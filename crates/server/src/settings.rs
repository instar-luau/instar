use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use super::Error;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Settings {
    pub(crate) diagnostics: Diagnostics,
    pub(crate) imports: Imports,
    pub(crate) has_snippets: bool,
    pub(crate) hints: Hints,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            diagnostics: Diagnostics::Open,
            imports: Imports::All,
            has_snippets: true,
            hints: Hints::default(),
        }
    }
}

impl Settings {
    pub(crate) fn read(mut value: Value) -> (Option<Self>, Vec<Error>) {
        if let Some(inner) = value.get_mut("instar") {
            value = inner.take();
        }

        if value.is_null() {
            return (None, Vec::new());
        }

        let Value::Object(fields) = value else {
            let message = format!("Expected a table of Instar settings, not `{value}`.");

            return (None, vec![Error::Invalid(message)]);
        };

        let mut settings = Self::default();
        let mut errors = Vec::new();

        for (name, value) in fields {
            let result = match name.as_str() {
                "diagnostics" => set(&mut settings.diagnostics, &name, value),
                "imports" => set(&mut settings.imports, &name, value),
                "snippets" => set(&mut settings.has_snippets, &name, value),

                "hints" => {
                    errors.extend(settings.hints.read(value));

                    Ok(())
                }

                _ => Err(unknown(&name)),
            };

            errors.extend(result.err());
        }

        (Some(settings), errors)
    }
}

fn set<Field: DeserializeOwned>(field: &mut Field, name: &str, value: Value) -> Result<(), Error> {
    *field = serde_json::from_value(value).map_err(|error| {
        Error::Invalid(format!("The Instar setting `{name}` is invalid: {error}."))
    })?;

    Ok(())
}

fn unknown(name: &str) -> Error {
    Error::Invalid(format!("There is no Instar setting called `{name}`."))
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Diagnostics {
    Open,
    Project,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Imports {
    All,
    Modules,
    Off,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Hint {
    Types,
    Parameters,
    Returns,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Hints {
    has_types: bool,
    has_parameters: bool,
    has_returns: bool,
}

impl Default for Hints {
    fn default() -> Self {
        Self {
            has_types: true,
            has_parameters: true,
            has_returns: true,
        }
    }
}

impl Hints {
    fn read(&mut self, value: Value) -> Vec<Error> {
        let Value::Object(fields) = value else {
            let message = format!("The Instar setting `hints` needs a table, not `{value}`.");

            return vec![Error::Invalid(message)];
        };

        fields
            .into_iter()
            .filter_map(|(name, value)| {
                let path = format!("hints.{name}");

                match name.as_str() {
                    "types" => set(&mut self.has_types, &path, value),
                    "parameters" => set(&mut self.has_parameters, &path, value),
                    "returns" => set(&mut self.has_returns, &path, value),
                    _ => Err(unknown(&path)),
                }
                .err()
            })
            .collect()
    }

    pub(crate) fn has(&self, hint: Hint) -> bool {
        match hint {
            Hint::Types => self.has_types,
            Hint::Parameters => self.has_parameters,
            Hint::Returns => self.has_returns,
        }
    }
}
