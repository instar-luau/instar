use std::path::Path;

use jsonc_parser::ParseOptions;

use crate::syntax::{is_identifier, literal::quoted};

const LIMIT: i64 = 1 << 53;

pub(super) fn is_data(path: &Path) -> bool {
    let Some((stem, extension)) = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.rsplit_once('.'))
    else {
        return false;
    };

    match extension {
        "json" | "jsonc" => ![".meta", ".model", ".project"]
            .iter()
            .any(|suffix| stem.ends_with(suffix)),

        "toml" | "yaml" | "yml" => true,
        _ => false,
    }
}

pub(super) fn convert(path: &Path, text: &str) -> Result<String, String> {
    let mut output = "return ".to_owned();

    match path.extension().and_then(|extension| extension.to_str()) {
        Some("json" | "jsonc") => json(
            &mut output,
            &jsonc_parser::parse_to_serde_value(text, &ParseOptions::default())
                .map_err(|error| error.to_string())?,
        ),

        Some("toml") => toml(
            &mut output,
            &toml::Value::Table(
                text.parse::<toml::Table>()
                    .map_err(|error| error.to_string())?,
            ),
        ),

        _ => yaml(
            &mut output,
            &yaml_serde::from_str(text).map_err(|error| error.to_string())?,
        ),
    }?;

    output.push('\n');

    Ok(output)
}

fn table<Item>(
    output: &mut String,
    items: impl IntoIterator<Item = Item>,
    write: impl Fn(&mut String, Item) -> Result<(), String>,
) -> Result<(), String> {
    output.push('{');

    for item in items {
        write(output, item)?;
        output.push_str(", ");
    }

    output.push('}');

    Ok(())
}

fn json(output: &mut String, value: &serde_json::Value) -> Result<(), String> {
    match value {
        serde_json::Value::Null => output.push_str("nil"),
        serde_json::Value::Bool(value) => output.push_str(&value.to_string()),
        serde_json::Value::Number(value) => output.push_str(&value.to_string()),
        serde_json::Value::String(value) => output.push_str(&quoted(value)),

        serde_json::Value::Array(values) => return table(output, values, json),

        serde_json::Value::Object(values) => {
            return table(output, values, |output, (name, value)| {
                key(output, name);

                json(output, value)
            });
        }
    }

    Ok(())
}

fn toml(output: &mut String, value: &toml::Value) -> Result<(), String> {
    match value {
        toml::Value::String(value) => output.push_str(&quoted(value)),
        toml::Value::Integer(value) => output.push_str(&value.to_string()),
        toml::Value::Float(value) => number(output, *value),
        toml::Value::Boolean(value) => output.push_str(&value.to_string()),
        toml::Value::Datetime(value) => output.push_str(&quoted(&value.to_string())),

        toml::Value::Array(values) => return table(output, values, toml),

        toml::Value::Table(values) => {
            return table(output, values, |output, (name, value)| {
                key(output, name);

                toml(output, value)
            });
        }
    }

    Ok(())
}

fn yaml(output: &mut String, value: &yaml_serde::Value) -> Result<(), String> {
    match value {
        yaml_serde::Value::Null => output.push_str("nil"),
        yaml_serde::Value::Bool(value) => output.push_str(&value.to_string()),
        yaml_serde::Value::String(value) => output.push_str(&quoted(value)),
        yaml_serde::Value::Tagged(tagged) => yaml(output, &tagged.value)?,

        yaml_serde::Value::Number(value) => {
            if let Some(integer) = value.as_i64() {
                if integer > LIMIT {
                    return Err("YAML integer exceeds the supported range.".to_owned());
                }

                output.push_str(&integer.to_string());
            } else if value.is_u64() {
                return Err("YAML integer exceeds the supported range.".to_owned());
            } else {
                number(
                    output,
                    value
                        .as_f64()
                        .ok_or_else(|| "Invalid YAML number.".to_owned())?,
                );
            }
        }

        yaml_serde::Value::Sequence(values) => return table(output, values, yaml),

        yaml_serde::Value::Mapping(values) => {
            return table(output, values, |output, (name, value)| {
                if let yaml_serde::Value::String(name) = name {
                    key(output, name);
                } else {
                    output.push('[');
                    yaml(output, name)?;
                    output.push_str("] = ");
                }

                yaml(output, value)
            });
        }
    }

    Ok(())
}

fn key(output: &mut String, name: &str) {
    if is_identifier(name) {
        output.push_str(name);
    } else {
        output.push('[');
        output.push_str(&quoted(name));
        output.push(']');
    }

    output.push_str(" = ");
}

fn number(output: &mut String, value: f64) {
    if value.is_nan() {
        output.push_str("0 / 0");
    } else if value.is_infinite() {
        output.push_str(if value > 0.0 {
            "math.huge"
        } else {
            "-math.huge"
        });
    } else {
        output.push_str(&value.to_string());
    }
}
