use std::borrow::Cow;

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, de::Error};

#[derive(Clone, Debug)]
pub(crate) struct Patterns(pub(crate) Gitignore);

impl<'de> Deserialize<'de> for Patterns {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        let mut builder = GitignoreBuilder::new("");

        for rule in Vec::<String>::deserialize(source)? {
            builder.add_line(None, &rule).map_err(Error::custom)?;
        }

        builder.build().map(Self).map_err(Error::custom)
    }
}

impl JsonSchema for Patterns {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Patterns".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "array", "items": { "type": "string" } })
    }
}
