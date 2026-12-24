use std::{borrow::Cow, fmt, marker::PhantomData};

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

use serde::{
    Deserialize, Deserializer,
    de::{Error, IntoDeserializer as _, MapAccess, Visitor, value::MapAccessDeserializer},
};

#[derive(Clone, Debug)]
pub(crate) enum Either<Text, Table> {
    Text(Text),
    Table(Table),
}

impl<'de, Text: Deserialize<'de>, Table: Deserialize<'de>> Deserialize<'de>
    for Either<Text, Table>
{
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        source.deserialize_any(Shapes(PhantomData))
    }
}

struct Shapes<Text, Table>(PhantomData<(Text, Table)>);

impl<'de, Text: Deserialize<'de>, Table: Deserialize<'de>> Visitor<'de> for Shapes<Text, Table> {
    type Value = Either<Text, Table>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a string or a table")
    }

    fn visit_str<Failure: Error>(self, value: &str) -> Result<Self::Value, Failure> {
        Text::deserialize(value.into_deserializer()).map(Either::Text)
    }

    fn visit_map<Access: MapAccess<'de>>(
        self,
        fields: Access,
    ) -> Result<Self::Value, Access::Error> {
        Table::deserialize(MapAccessDeserializer::new(fields)).map(Either::Table)
    }
}

impl<Text: JsonSchema, Table: JsonSchema> JsonSchema for Either<Text, Table> {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Either".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "anyOf": [generator.subschema_for::<Text>(), generator.subschema_for::<Table>()]
        })
    }
}
