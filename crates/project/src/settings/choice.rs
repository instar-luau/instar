use std::{any::type_name, borrow::Cow};

use instar_format::{BlankLines, LineEnding, Order, Quotes};
use instar_lint::Preset;
use instar_syntax::Mode;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, de::Error};
use serde_json::json;

use super::{
    model::{Binding, Require, Security},
    rules::Level,
};

pub(crate) trait Named: Copy + 'static {
    const NAMES: &'static [(&'static str, Self, &'static str)];
}

pub(crate) fn name<Value: Named + PartialEq>(value: Value) -> &'static str {
    Value::NAMES
        .iter()
        .find(|(_, other, _)| *other == value)
        .map_or("", |(name, ..)| name)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Choice<Value>(pub(crate) Value);

impl<'de, Value: Named> Deserialize<'de> for Choice<Value> {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        let given = String::deserialize(source)?;

        let value = Value::NAMES
            .iter()
            .find_map(|(name, value, _)| (*name == given).then_some(*value));

        value.map(Self).ok_or_else(|| {
            let names: Vec<_> = Value::NAMES
                .iter()
                .map(|(name, ..)| format!("`{name}`"))
                .collect();

            Error::custom(format!(
                "Expected one of {}, not `{given}`.",
                names.join(", ")
            ))
        })
    }
}

impl<Value: Named> JsonSchema for Choice<Value> {
    fn schema_name() -> Cow<'static, str> {
        let path = type_name::<Value>();

        path.rsplit("::").next().unwrap_or(path).into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let names: Vec<_> = Value::NAMES
            .iter()
            .map(|(name, _, meaning)| json!({ "const": name, "description": meaning }))
            .collect();

        json_schema!({ "type": "string", "oneOf": names })
    }
}

impl Named for Mode {
    const NAMES: &'static [(&'static str, Self, &'static str)] = &[
        (
            "nonstrict",
            Self::NonStrict,
            "Allows `any` for unannotated values.",
        ),
        (
            "strict",
            Self::Strict,
            "Checks uses against inferred types.",
        ),
        ("nocheck", Self::NoCheck, "Reports syntax errors only."),
    ];
}

impl Named for LineEnding {
    const NAMES: &'static [(&'static str, Self, &'static str)] = &[
        ("lf", Self::LineFeed, "`\\n`."),
        ("crlf", Self::CarriageReturnLineFeed, "`\\r\\n`."),
    ];
}

impl Named for Quotes {
    const NAMES: &'static [(&'static str, Self, &'static str)] = &[
        (
            "double",
            Self::Double,
            "Double quotes unless single quotes avoid escapes.",
        ),
        (
            "single",
            Self::Single,
            "Single quotes unless double quotes avoid escapes.",
        ),
        ("preserve", Self::Preserve, "Existing delimiters."),
    ];
}

impl Named for Order {
    const NAMES: &'static [(&'static str, Self, &'static str)] = &[
        ("preserve", Self::Preserve, "As written."),
        ("alphabetical", Self::Alphabetical, "By path."),
        ("grouped", Self::Grouped, "By group, then by path."),
    ];
}

impl Named for BlankLines {
    const NAMES: &'static [(&'static str, Self, &'static str)] = &[
        (
            "between_groups",
            Self::BetweenGroups,
            "One blank line between groups.",
        ),
        ("none", Self::None, "No blank lines between groups."),
    ];
}

impl Named for Preset {
    const NAMES: &'static [(&'static str, Self, &'static str)] = &[
        ("default", Self::Default, "Rules that find likely mistakes."),
        ("all", Self::All, "Every rule."),
        ("none", Self::None, "Only rules with a level of their own."),
    ];
}

impl Named for Level {
    const NAMES: &'static [(&'static str, Self, &'static str)] = &[
        ("off", Self::Off, "Reports nothing."),
        ("hint", Self::Hint, "Subtle suggestion in editors."),
        ("info", Self::Information, "Only informs."),
        ("warn", Self::Warning, "Counts toward the warning limit."),
        ("error", Self::Error, "Fails the command."),
    ];
}

impl Named for Security {
    const NAMES: &'static [(&'static str, Self, &'static str)] = &[
        ("local", Self::Local, "APIs of local scripts."),
        ("plugin", Self::Plugin, "APIs of Studio plugins."),
        ("roblox", Self::Roblox, "APIs that only Roblox may use."),
    ];
}

impl Named for Binding {
    const NAMES: &'static [(&'static str, Self, &'static str)] = &[
        ("local", Self::Local, "`local`."),
        ("const", Self::Const, "`const`."),
    ];
}

impl Named for Require {
    const NAMES: &'static [(&'static str, Self, &'static str)] = &[
        ("string", Self::String, "Path in a string."),
        (
            "instance",
            Self::Instance,
            "Instance, such as `script.Parent.module`.",
        ),
    ];
}
