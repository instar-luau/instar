use std::{borrow::Cow, collections::BTreeMap, fmt};

use instar_lint::{Options, Preset, Rule, Severity};
use instar_syntax::is_name;
use regex::Regex;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

use serde::{
    Deserialize, Deserializer,
    de::{DeserializeSeed, Error, MapAccess, Visitor},
};

use serde_json::{Map, Value};

use super::{choice::Choice, either::Either, patterns::Patterns};

const PARAMETERS: [(Rule, &[&str]); 4] = [
    (
        Rule::UnusedVariable,
        &[
            "parameters",
            "loop_variables",
            "global_functions",
            "ignore_pattern",
        ],
    ),
    (Rule::PreferConst, &["mutated_tables_stay_local"]),
    (Rule::RestrictedGlobals, &["names"]),
    (Rule::RestrictedModulePaths, &["paths"]),
];

fn parameters(rule: Rule) -> &'static [&'static str] {
    PARAMETERS
        .iter()
        .find(|(other, _)| *other == rule)
        .map_or(&[], |(_, names)| *names)
}

/// How much the findings of a rule matter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Level {
    Off,
    Hint,
    Information,
    Warning,
    Error,
}

impl Level {
    fn severity(self) -> Option<Severity> {
        match self {
            Self::Off => None,
            Self::Hint => Some(Severity::Hint),
            Self::Information => Some(Severity::Information),
            Self::Warning => Some(Severity::Warning),
            Self::Error => Some(Severity::Error),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Lint {
    pub(crate) exclude: Option<Patterns>,
    preset: Option<Choice<Preset>>,
    rules: BTreeMap<Rule, Change>,
}

#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct Change {
    /// How much findings matter, whatever the preset says.
    #[schemars(extend("default" = "warn"))]
    level: Option<Choice<Level>>,

    /// Report unused function parameters.
    #[schemars(extend("default" = false))]
    parameters: Option<bool>,

    /// Report unused loop variables.
    #[schemars(extend("default" = false))]
    loop_variables: Option<bool>,

    /// Report global functions that the file does not use.
    #[schemars(extend("default" = false))]
    global_functions: Option<bool>,

    /// Regular expression for names to skip.
    #[schemars(extend("default" = "^_"))]
    ignore_pattern: Option<Pattern>,

    /// Keep tables whose contents change `local`.
    #[schemars(extend("default" = false))]
    mutated_tables_stay_local: Option<bool>,

    /// Global names with the reasons for avoiding them.
    names: Option<Reasons<true>>,

    /// Import paths with the reasons for avoiding them.
    paths: Option<Reasons<false>>,
}

impl Change {
    fn has(&self, parameter: &str) -> bool {
        match parameter {
            "parameters" => self.parameters.is_some(),
            "loop_variables" => self.loop_variables.is_some(),
            "global_functions" => self.global_functions.is_some(),
            "ignore_pattern" => self.ignore_pattern.is_some(),
            "mutated_tables_stay_local" => self.mutated_tables_stay_local.is_some(),
            "names" => self.names.is_some(),
            "paths" => self.paths.is_some(),
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
struct Pattern(Regex);

impl<'de> Deserialize<'de> for Pattern {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        Regex::new(&String::deserialize(source)?)
            .map(Self)
            .map_err(Error::custom)
    }
}

impl JsonSchema for Pattern {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Pattern".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "format": "regex" })
    }
}

#[derive(Clone, Debug)]
struct Reasons<const HAS_NAMES: bool>(BTreeMap<String, String>);

impl<'de, const HAS_NAMES: bool> Deserialize<'de> for Reasons<HAS_NAMES> {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        let reasons = BTreeMap::<String, String>::deserialize(source)?;

        for (key, reason) in &reasons {
            if HAS_NAMES && !is_name(key) {
                return Err(Error::custom(format!("`{key}` is not a global name.")));
            }

            if key.is_empty() || key.trim() != key {
                return Err(Error::custom(format!("`{key}` is not an import path.")));
            }

            if reason.trim().is_empty() {
                return Err(Error::custom(format!("Give a reason for `{key}`.")));
            }
        }

        Ok(Self(reasons))
    }
}

impl<const HAS_NAMES: bool> JsonSchema for Reasons<HAS_NAMES> {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Reasons".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let pattern = if HAS_NAMES {
            "^[A-Za-z_][A-Za-z0-9_]*$"
        } else {
            r"^\S(.*\S)?$"
        };

        json_schema!({
            "type": "object",
            "propertyNames": { "type": "string", "pattern": pattern },
            "additionalProperties": { "type": "string", "pattern": r"\S" }
        })
    }
}

impl<'de> Deserialize<'de> for Lint {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        source.deserialize_map(Entries)
    }
}

struct Entries;

impl<'de> Visitor<'de> for Entries {
    type Value = Lint;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a table of lint settings")
    }

    fn visit_map<Access: MapAccess<'de>>(
        self,
        mut entries: Access,
    ) -> Result<Self::Value, Access::Error> {
        let mut lint = Lint::default();

        while let Some(field) = entries.next_key()? {
            match field {
                Field::Exclude => lint.exclude = Some(entries.next_value()?),
                Field::Preset => lint.preset = Some(entries.next_value()?),

                Field::Rule(rule) => {
                    lint.rules
                        .insert(rule, entries.next_value_seed(Entry(rule))?);
                }
            }
        }

        Ok(lint)
    }
}

enum Field {
    Exclude,
    Preset,
    Rule(Rule),
}

impl<'de> Deserialize<'de> for Field {
    fn deserialize<Source: Deserializer<'de>>(source: Source) -> Result<Self, Source::Error> {
        let name = String::deserialize(source)?;

        match name.as_str() {
            "exclude" => Ok(Self::Exclude),
            "preset" => Ok(Self::Preset),
            _ => Rule::named(&name).map(Self::Rule).map_err(Error::custom),
        }
    }
}

struct Entry(Rule);

impl<'de> DeserializeSeed<'de> for Entry {
    type Value = Change;

    fn deserialize<Source: Deserializer<'de>>(
        self,
        source: Source,
    ) -> Result<Self::Value, Source::Error> {
        let change = match Either::<Choice<Level>, Change>::deserialize(source)? {
            Either::Text(level) => Change {
                level: Some(level),
                ..Change::default()
            },

            Either::Table(change) => change,
        };

        let accepted = parameters(self.0);

        let unknown = PARAMETERS
            .iter()
            .flat_map(|(_, names)| *names)
            .find(|name| change.has(name) && !accepted.contains(name));

        match unknown {
            Some(name) => Err(Error::custom(format!(
                "`{}` has no setting called `{name}`.",
                self.0.name()
            ))),

            None => Ok(change),
        }
    }
}

impl JsonSchema for Lint {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Lint".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let level = generator.subschema_for::<Choice<Level>>();
        let change = Change::json_schema(generator);

        let mut fields: Map<_, _> = Rule::ALL
            .iter()
            .map(|rule| {
                let mut change = change.clone();

                if let Some(Value::Object(fields)) = change.get_mut("properties") {
                    fields.retain(|name, _| {
                        name == "level" || parameters(*rule).contains(&name.as_str())
                    });
                }

                let schema = json_schema!({
                    "description": rule.description(),
                    "anyOf": [level.clone(), change]
                });

                (rule.name().to_owned(), schema.to_value())
            })
            .collect();

        let mut exclude = generator.subschema_for::<Patterns>();
        let mut preset = generator.subschema_for::<Choice<Preset>>();

        exclude.insert(
            "description".to_owned(),
            "More files to leave out, or `!` patterns for ignored files to lint.".into(),
        );

        preset.insert("description".to_owned(), "Rules to start with.".into());
        preset.insert("default".to_owned(), "default".into());
        fields.insert("exclude".to_owned(), exclude.to_value());
        fields.insert("preset".to_owned(), preset.to_value());

        json_schema!({ "type": "object", "properties": fields, "additionalProperties": false })
    }
}

#[derive(Default)]
pub(crate) struct Selected {
    pub(crate) options: Options,
    preset: Preset,
    levels: BTreeMap<Rule, Level>,
}

impl Selected {
    pub(crate) fn apply(&mut self, lint: &Lint) {
        if let Some(Choice(preset)) = lint.preset {
            self.preset = preset;
        }

        for (rule, change) in &lint.rules {
            let level = self.levels.entry(*rule).or_insert(Level::Warning);

            if let Some(Choice(changed)) = change.level {
                *level = changed;
            }

            let options = &mut self.options;
            let unused = &mut options.unused;

            for (option, changed) in [
                (&mut unused.parameters, change.parameters),
                (&mut unused.loop_variables, change.loop_variables),
                (&mut unused.global_functions, change.global_functions),
                (
                    &mut options.mutated_tables_stay_local,
                    change.mutated_tables_stay_local,
                ),
            ] {
                *option = changed.unwrap_or(*option);
            }

            if let Some(Pattern(pattern)) = &change.ignore_pattern {
                unused.ignored = Some(pattern.clone());
            }

            if let Some(Reasons(names)) = &change.names {
                options.restricted_globals.extend(names.clone());
            }

            if let Some(Reasons(paths)) = &change.paths {
                options.restricted_paths.extend(paths.clone());
            }
        }
    }

    pub(crate) fn finish(mut self) -> Options {
        for rule in Rule::ALL {
            let severity = match self.levels.get(rule) {
                Some(level) => level.severity(),

                None => self
                    .preset
                    .includes(rule.group())
                    .then_some(Severity::Warning),
            };

            self.options.set(*rule, severity);
        }

        self.options
    }
}
