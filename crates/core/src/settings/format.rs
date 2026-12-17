//! Source layout and import order.

use std::num::NonZeroUsize;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Patterns, schema};

/// Formatting overrides for selected files.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Configuration {
    /// Replace shared inclusions. `[]` selects nothing.
    pub include: Option<Patterns>,

    /// Replace shared exclusions. `[]` clears them.
    pub exclude: Option<Patterns>,

    /// Target columns per line; tokens can exceed it.
    pub width: NonZeroUsize,

    /// One tab or `indent_width` spaces per level.
    pub indent_style: Indentation,

    /// Columns per level, including tabs when wrapping.
    pub indent_width: NonZeroUsize,

    /// Bytes emitted at line breaks.
    pub line_ending: LineEnding,

    /// Delimiter choice and escape preferences.
    pub quote_style: Quotes,

    /// End whole files with a newline.
    #[serde(rename = "final_newline")]
    pub should_emit_final_newline: bool,

    /// Sort and separate import declarations.
    pub require: Requires,
}

impl Default for Configuration {
    fn default() -> Self {
        Self {
            include: None,
            exclude: None,
            width: NonZeroUsize::new(120).expect("Internal error: default line width is zero."),
            indent_style: Indentation::default(),
            indent_width: NonZeroUsize::new(4)
                .expect("Internal error: default indentation width is zero."),
            line_ending: LineEnding::default(),
            quote_style: Quotes::default(),
            should_emit_final_newline: true,
            require: Requires::default(),
        }
    }
}

/// Characters emitted per nesting level.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Indentation {
    /// One tab measured at `indent_width` columns.
    #[default]
    Tabs,

    /// `indent_width` spaces per level.
    Spaces,
}

/// Output newline encoding.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema, Serialize)]
pub enum LineEnding {
    /// Single line feed (`\n`).
    #[default]
    #[serde(rename = "lf")]
    LineFeed,

    /// Carriage return and line feed (`\r\n`).
    #[serde(rename = "crlf")]
    CarriageReturnLineFeed,
}

/// Delimiters for quoted string literals.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Quotes {
    /// Prefer double quotes unless single quotes avoid escapes.
    #[default]
    PreferDouble,

    /// Prefer single quotes unless double quotes avoid escapes.
    PreferSingle,

    /// Force double quotes, escaping as needed.
    Double,

    /// Force single quotes, escaping as needed.
    Single,

    /// Keep original delimiters.
    Preserve,
}

/// Order and spacing within import blocks.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Requires {
    /// Keep source order or sort by path or group.
    pub order: Order,

    /// First match wins; unmatched imports come last.
    #[schemars(extend("uniqueItems" = true))]
    pub groups: Vec<Group>,

    /// Spacing between adjacent groups.
    pub blank_lines: BlankLines,
}

impl Default for Requires {
    fn default() -> Self {
        Self {
            order: Order::default(),
            groups: vec![
                Group::Standard(StandardGroup::Alias),
                Group::Standard(StandardGroup::Relative),
                Group::Standard(StandardGroup::Other),
            ],
            blank_lines: BlankLines::default(),
        }
    }
}

/// Sorting within service, module and member blocks.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// Keep source order within blocks.
    #[default]
    Preserve,

    /// Sort by path, not binding name.
    Alphabetical,

    /// Sort by group, then path.
    Grouped,
}

/// Separation at group boundaries.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlankLines {
    /// Insert one blank line.
    #[default]
    BetweenGroups,

    /// Keep groups adjacent.
    None,
}

/// Match by built-in prefix or custom glob.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(untagged)]
pub enum Group {
    /// Built-in category such as `relative`.
    Standard(StandardGroup),

    /// Named group of path globs.
    Custom(CustomGroup),
}

/// Prefixes checked in configured order.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StandardGroup {
    /// Paths starting with `@`.
    Alias,

    /// Paths starting with `./` or `../`.
    Relative,

    /// Catch all remaining paths, shadowing later groups.
    Other,
}

/// Membership requires any matching glob.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CustomGroup {
    /// Unique nonblank name outside `alias`, `relative`, `other`.
    #[schemars(extend("allOf" = [schema::pattern()], "not" = { "enum": ["alias", "relative", "other"] }))]
    pub name: String,

    /// One or more globs matching `require` paths.
    #[schemars(length(min = 1), extend("items" = schema::pattern()))]
    pub patterns: Vec<String>,
}
