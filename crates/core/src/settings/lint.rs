//! Rule selection and severity overrides.

use std::{collections::BTreeMap, mem};

use figment::value::{Dict, Value};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

use super::{Patterns, schema};

/// Lint rules and the files they apply to.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Configuration {
    /// Replace shared inclusions. `[]` selects nothing.
    pub include: Option<Patterns>,

    /// Replace shared exclusions. `[]` clears them.
    pub exclude: Option<Patterns>,

    /// Last preset wins. `[]` selects correctness rules.
    pub presets: Vec<Preset>,

    /// Case-sensitive overrides. A severity string also enables the rule.
    #[schemars(schema_with = "rules", extend("propertyNames" = schema::identifier()))]
    pub rules: BTreeMap<String, Rule>,
}

/// Starting selection before individual overrides.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    /// Correctness group only.
    Correctness,

    /// Correctness and recommended groups.
    Recommended,

    /// Includes optional style rules.
    All,

    /// Enable only explicitly selected rules.
    None,
}

/// Omitted fields keep inherited settings.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rule {
    /// Override the preset's selection for this rule.
    #[serde(rename = "enabled")]
    pub is_enabled: Option<bool>,

    /// Changing severity alone leaves disabled rules off.
    pub severity: Option<Severity>,

    /// Rule options such as `unused_variable`'s ignore pattern.
    pub settings: Option<Settings>,
}

/// Options tagged with the rule they configure.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Must match the enclosing rule name exactly.
    #[schemars(extend("allOf" = [schema::identifier()]))]
    pub rule: String,

    /// Unknown options are errors.
    #[serde(default)]
    #[schemars(with = "BTreeMap<String, serde_json::Value>")]
    pub parameters: BTreeMap<String, Value>,
}

/// Effect on diagnostics and exit status.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Fail the lint command.
    Error,

    /// Count toward `--warning-limit`.
    #[serde(rename = "warn")]
    Warning,

    /// Informational finding outside the warning count.
    #[serde(rename = "info")]
    Information,

    /// Editor suggestion outside the warning count.
    Hint,
}

pub(super) fn normalize(values: &mut Dict) {
    let Some(Value::Dict(_, lint)) = values.get_mut("lint") else {
        return;
    };

    let Some(Value::Dict(_, rules)) = lint.get_mut("rules") else {
        return;
    };

    for rule in rules.values_mut() {
        if let Value::String(tag, severity) = rule {
            *rule = Value::Dict(
                *tag,
                Dict::from([
                    ("enabled".to_owned(), Value::Bool(*tag, true)),
                    (
                        "severity".to_owned(),
                        Value::String(*tag, mem::take(severity)),
                    ),
                ]),
            );
        }
    }
}

fn rules(generator: &mut SchemaGenerator) -> Schema {
    let mut schema = BTreeMap::<String, Rule>::json_schema(generator);

    schema.insert(
        "additionalProperties".to_owned(),
        json_schema!({
            "anyOf": [
                generator.subschema_for::<Severity>(),
                generator.subschema_for::<Rule>()
            ]
        })
        .into(),
    );

    schema
}
