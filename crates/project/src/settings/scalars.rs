use std::{borrow::Cow, fmt, num::NonZeroUsize, path::PathBuf};

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

use serde::{
    Deserialize, Deserializer,
    de::{Error, Visitor},
};

use super::{
    choice::{Choice, Named as _},
    model::Security,
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Support(pub(crate) Option<Security>);

impl<'de> Deserialize<'de> for Support {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        struct Shapes;

        impl Visitor<'_> for Shapes {
            type Value = Support;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("`true`, `false`, or a level of security")
            }

            fn visit_bool<Failure: Error>(self, value: bool) -> Result<Self::Value, Failure> {
                Ok(Support(value.then_some(Security::None)))
            }

            fn visit_str<Failure: Error>(self, value: &str) -> Result<Self::Value, Failure> {
                Security::NAMES
                    .iter()
                    .find(|(name, ..)| *name == value)
                    .map(|(_, security, _)| Support(Some(*security)))
                    .ok_or_else(|| {
                        let names: Vec<_> = Security::NAMES
                            .iter()
                            .map(|(name, ..)| format!("`{name}`"))
                            .collect();

                        Error::custom(format!(
                            "Expected one of `true`, `false`, {}, not `{value}`.",
                            names.join(", ")
                        ))
                    })
            }
        }

        source.deserialize_any(Shapes)
    }
}

impl JsonSchema for Support {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Support".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "anyOf": [{ "type": "boolean" }, generator.subschema_for::<Choice<Security>>()]
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Indent(pub(crate) Option<NonZeroUsize>);

impl<'de> Deserialize<'de> for Indent {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        struct Shapes;

        impl Visitor<'_> for Shapes {
            type Value = Indent;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a number of spaces or `tabs`")
            }

            fn visit_u64<Failure: Error>(self, value: u64) -> Result<Self::Value, Failure> {
                usize::try_from(value)
                    .ok()
                    .and_then(NonZeroUsize::new)
                    .map(|width| Indent(Some(width)))
                    .ok_or_else(|| {
                        Error::custom(format!(
                            "Expected a number of spaces or `tabs`, not `{value}`."
                        ))
                    })
            }

            fn visit_i64<Failure: Error>(self, value: i64) -> Result<Self::Value, Failure> {
                self.visit_u64(u64::try_from(value).unwrap_or_default())
            }

            fn visit_str<Failure: Error>(self, value: &str) -> Result<Self::Value, Failure> {
                if value == "tabs" {
                    return Ok(Indent(None));
                }

                Err(Error::custom(format!(
                    "Expected a number of spaces or `tabs`, not `{value}`."
                )))
            }
        }

        source.deserialize_any(Shapes)
    }
}

impl JsonSchema for Indent {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Indent".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "anyOf": [{ "type": "integer", "minimum": 1 }, { "type": "string", "const": "tabs" }]
        })
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Definition(pub(crate) PathBuf);

impl Definition {
    pub(crate) fn is_documentation(&self) -> bool {
        self.0
            .extension()
            .is_some_and(|extension| extension == "json")
    }
}

impl<'de> Deserialize<'de> for Definition {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        let path = PathBuf::deserialize(source)?;

        match path.extension().and_then(|extension| extension.to_str()) {
            Some("luau" | "lua" | "json") => Ok(Self(path)),

            _ => Err(Error::custom(format!(
                "Expected a `.luau` or `.json` file, not `{}`.",
                path.display()
            ))),
        }
    }
}

impl JsonSchema for Definition {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Definition".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": r"\.(luau|lua|json)$" })
    }
}
