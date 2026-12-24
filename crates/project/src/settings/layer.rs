use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
    path::{Path, PathBuf},
};

use globset::{Glob, GlobSetBuilder};
use instar_format::{BlankLines, Group, LineEnding, Order, Quotes};
use instar_syntax::Mode;
use schemars::{JsonSchema, Schema, SchemaGenerator, generate::SchemaSettings, json_schema};
use serde::{Deserialize, Deserializer, de::Error};
use serde_json::{Map, Value};

use super::{
    choice::Choice,
    either::Either,
    model::{Binding, Require},
    patterns::Patterns,
    rules::Lint,
    scalars::{Definition, Indent, Support},
};

use crate::{Origin, Problem};

/// Value of a Luau flag.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(untagged)]
pub enum Flag {
    /// Turns a feature on or off.
    Boolean(bool),

    /// Limits a feature.
    Integer(i32),
}

/// Settings of a folder and everything below it.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(title = "Instar")]
pub(crate) struct Layer {
    /// Files to treat like ignored ones, in the syntax of `.gitignore`. Instar uses their types and
    /// suggests importing them, but reports nothing in them and leaves them as they are. A pattern
    /// such as `!generated` does the opposite.
    pub(crate) exclude: Option<Patterns>,

    /// Support for Roblox, or the APIs that scripts may use. Omit to follow the project's instances.
    pub(crate) roblox: Option<Support>,

    /// Extra names that count as declared.
    pub(crate) globals: Vec<String>,

    /// Luau declaration files in the order they load, and JSON files that document them.
    pub(crate) definitions: Vec<Definition>,

    /// Sourcemaps to use instead of Rojo projects. `[]` uses none.
    pub(crate) sourcemaps: Option<Vec<PathBuf>>,

    /// Type checking.
    pub(crate) check: Check,

    /// Linting.
    pub(crate) lint: Lint,

    /// Formatting.
    pub(crate) format: Format,

    /// Imports, both suggested and formatted ones.
    pub(crate) imports: Imports,

    /// Luau flags by name, without `FFlag` or `FInt`.
    pub(crate) flags: BTreeMap<String, Flag>,

    #[serde(skip)]
    pub(crate) file: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Check {
    /// More files to leave out, or `!` patterns for ignored files to check.
    pub(crate) exclude: Option<Patterns>,

    /// Mode of files without a directive such as `--!strict`.
    #[schemars(extend("default" = "nonstrict"))]
    pub(crate) mode: Option<Choice<Mode>>,
}

#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Format {
    /// More files to leave out, or `!` patterns for ignored files to format.
    pub(crate) exclude: Option<Patterns>,

    /// Columns that a line should fit in.
    #[schemars(extend("default" = 120))]
    pub(crate) width: Option<NonZeroUsize>,

    /// Spaces per level, or `tabs`.
    #[schemars(extend("default" = "tabs"))]
    pub(crate) indent: Option<Indent>,

    /// Delimiters of quoted strings.
    #[schemars(extend("default" = "double"))]
    pub(crate) quotes: Option<Choice<Quotes>>,

    /// Characters that end a line.
    #[schemars(extend("default" = "lf"))]
    pub(crate) line_ending: Option<Choice<LineEnding>>,
}

#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Imports {
    /// Modules to never suggest.
    pub(crate) exclude: Option<Patterns>,

    /// Keyword of added imports. Omit to follow the project's code.
    pub(crate) binding: Option<Choice<Binding>>,

    /// How added imports refer to a module. Omit to follow the project's code.
    pub(crate) require: Option<Choice<Require>>,

    /// Order of neighbouring imports.
    #[schemars(extend("default" = "preserve"))]
    pub(crate) order: Option<Choice<Order>>,

    /// Groups in order. The first match wins, and other paths go last.
    #[schemars(extend("default" = ["alias", "relative", "other"]))]
    pub(crate) groups: Option<Groups>,

    /// Lines between groups.
    #[schemars(extend("default" = "between_groups"))]
    pub(crate) blank_lines: Option<Choice<BlankLines>>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
enum Standard {
    /// Paths starting with `@`.
    Alias,

    /// Paths starting with `./` or `../`.
    Relative,

    /// Every other path.
    Other,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Custom {
    /// Unique name.
    name: String,

    /// Path globs.
    #[schemars(length(min = 1), inner(pattern(r"\S")))]
    patterns: Vec<String>,
}

/// Import groups with different names.
#[derive(Clone, Debug)]
pub(crate) struct Groups(pub(crate) Vec<Group>);

impl<'de> Deserialize<'de> for Groups {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        let mut names = BTreeSet::new();
        let mut groups = Vec::new();

        for group in Vec::<Either<Standard, Custom>>::deserialize(source)? {
            let (name, group) = match group {
                Either::Text(Standard::Alias) => ("alias".to_owned(), Group::Alias),
                Either::Text(Standard::Relative) => ("relative".to_owned(), Group::Relative),
                Either::Text(Standard::Other) => ("other".to_owned(), Group::Other),

                Either::Table(Custom { name, patterns }) => {
                    if name.trim().is_empty() || patterns.is_empty() {
                        return Err(Error::custom("A group needs a name and a pattern."));
                    }

                    if matches!(name.as_str(), "alias" | "relative" | "other") {
                        return Err(Error::custom(format!("`{name}` is a built-in group.")));
                    }

                    let mut set = GlobSetBuilder::new();

                    for pattern in &patterns {
                        if pattern.trim().is_empty() {
                            return Err(Error::custom("Expected a path pattern."));
                        }

                        set.add(Glob::new(pattern).map_err(Error::custom)?);
                    }

                    let set = set.build().map_err(Error::custom)?;

                    (name, Group::Matching(set))
                }
            };

            if names.contains(&name) {
                return Err(Error::custom(format!("The group `{name}` appears twice.")));
            }

            names.insert(name);
            groups.push(group);
        }

        Ok(Self(groups))
    }
}

impl JsonSchema for Groups {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Groups".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "array",
            "items": generator.subschema_for::<Either<Standard, Custom>>(),
            "uniqueItems": true
        })
    }
}

impl Layer {
    pub(crate) fn parse(path: &Path, text: &str) -> Result<Self, Problem> {
        toml::from_str(text)
            .map(|layer| Self {
                file: Some(path.to_owned()),
                ..layer
            })
            .map_err(|error| Problem {
                origin: Origin::Settings,
                path: Some(path.to_owned()),
                range: error.span().unwrap_or_default(),
                message: error.message().to_owned(),
            })
    }

    pub(crate) fn assign(assignment: &str) -> Result<Self, Problem> {
        assigned(assignment)
            .and_then(|value| serde_json::from_value(value).map_err(|error| error.to_string()))
            .map_err(|message| Problem {
                origin: Origin::Settings,
                path: None,
                range: 0..0,
                message: format!("`{assignment}`: {message}"),
            })
    }
}

pub(crate) fn assigned(assignment: &str) -> Result<Value, String> {
    let (field, value) = assignment.split_once('=').ok_or("Expected `FIELD=JSON`.")?;

    let value: Value = serde_json::from_str(value).map_err(|error| error.to_string())?;

    Ok(field.rsplit('.').fold(value, |value, name| {
        Value::Object(Map::from_iter([(name.to_owned(), value)]))
    }))
}

/// Describes `instar.toml` as JSON Schema.
#[must_use]
pub fn schema() -> Schema {
    let mut schema = SchemaSettings::draft07()
        .into_generator()
        .into_root_schema_for::<Layer>();

    simplify(schema.ensure_object());

    schema
}

fn simplify(schema: &mut Map<String, Value>) {
    if schema.get("default").is_some_and(Value::is_null) {
        schema.remove("default");
    }

    if let Some(Value::Array(types)) = schema.get_mut("type") {
        types.retain(|kind| kind != "null");

        if let [kind] = types.as_slice() {
            let kind = kind.clone();
            schema.insert("type".to_owned(), kind);
        }
    }

    if let Some(Value::Array(shapes)) = schema.get_mut("anyOf") {
        shapes.retain(|shape| shape.get("type").is_none_or(|kind| kind != "null"));

        if let [Value::Object(shape)] = shapes.as_mut_slice() {
            let shape = std::mem::take(shape);
            schema.remove("anyOf");
            schema.extend(shape);
        }
    }

    for value in schema.values_mut() {
        match value {
            Value::Object(value) => simplify(value),

            Value::Array(values) => values
                .iter_mut()
                .filter_map(Value::as_object_mut)
                .for_each(simplify),

            _ => {}
        }
    }
}
