//! Comparison of Luau-named lint rules against Luau's own linter.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use instar_core::{
    lint::{Prepared, Symbols, lint, rules},
    settings::Configuration,
};

const REFERENCE: &str = "tests/oracle/reference";

type Position = (usize, usize);

/// Rules whose Luau results are wrong in any input with a class declaration: Luau's linter has no
/// class handler, so it reads a class name instead of assigning it and never declares a
/// `local class` binding.
const CLASS_DEFECTS: &[&str] = &[
    "GlobalUsedAsLocal",
    "LocalShadow",
    "LocalUnused",
    "UninitializedLocal",
    "UnknownGlobal",
];

/// Rules Luau reports for every exported binding because its linter does not know importers use
/// them.
const EXPORT_DEFECTS: &[&str] = &["FunctionUnused", "LocalUnused"];

/// Rules where Luau also uses inferred types. Instar only reports the cases it can decide from
/// syntax, so Luau findings that Instar misses for these rules don't count as failures.
const TYPED_RULES: &[&str] = &["DeprecatedApi", "FormatString", "TableOperations"];

struct Finding {
    rule: String,
    start: Position,
    end: Position,
}

struct Record {
    name: String,
    findings: Vec<Finding>,
    has_class: bool,
    declaration_ends: BTreeSet<usize>,
}

impl Record {
    /// Whether Luau reports this finding only because of one of its linter defects:
    ///
    /// - [`CLASS_DEFECTS`] and [`EXPORT_DEFECTS`].
    /// - A declared function's location ends at the following token, so `SameLineStatement`
    ///   reports the next statement.
    /// - Global `FunctionUnused` skips type annotations, so `typeof(name)` is not a read.
    /// - Calls skip their explicit type arguments, so `typeof(name)` inside `<<...>>(` is not a
    ///   read for `LocalUnused`.
    fn is_luau_defect(&self, source: &str, finding: &Finding) -> bool {
        let (row, column) = finding.start;
        let line = source.lines().nth(row).unwrap_or_default();

        let name = line
            .get(
                column..if finding.end.0 == row {
                    finding.end.1
                } else {
                    column
                },
            )
            .unwrap_or_default();

        let rule = finding.rule.as_str();

        (self.has_class && CLASS_DEFECTS.contains(&rule))
            || (EXPORT_DEFECTS.contains(&rule) && line.trim_start().starts_with("export "))
            || match rule {
                "SameLineStatement" => self.declaration_ends.contains(&row),

                "FunctionUnused" => {
                    line.trim_start().starts_with("function ")
                        && mentions(source, name, "typeof(", ")")
                }

                "LocalUnused" => mentions(source, name, "<<", ">>("),
                _ => false,
            }
    }
}

/// Whether `name` is a word between some `opening` and the next `closing`.
fn mentions(source: &str, name: &str, opening: &str, closing: &str) -> bool {
    source.match_indices(opening).any(|(index, _)| {
        let rest = &source[index + opening.len()..];

        rest.find(closing).is_some_and(|end| {
            rest[..end]
                .split(|character: char| !(character.is_alphanumeric() || character == '_'))
                .any(|word| word == name)
        })
    })
}

fn position(text: &str) -> Position {
    let (line, column) = text.split_once(':').expect("oracle position");

    (
        line.parse().expect("oracle line"),
        column.parse().expect("oracle column"),
    )
}

fn records() -> Vec<Record> {
    let mut result = Vec::new();

    for set in ["files", "snippets"] {
        let text = fs::read_to_string(Path::new(REFERENCE).join(format!("{set}.txt")))
            .expect("oracle reference; run `git submodule update --init`");

        for chunk in text.split("\nend\n") {
            let mut lines = chunk.lines();

            let Some(name) = lines.next().and_then(|line| line.strip_prefix("input ")) else {
                continue;
            };

            if name.contains('#') || !chunk.contains("\naccepted") {
                continue;
            }

            let mut record = Record {
                name: name.to_owned(),
                findings: Vec::new(),
                has_class: false,
                declaration_ends: BTreeSet::new(),
            };

            for line in lines {
                let fields: Vec<&str> = line.split(' ').collect();

                match fields.as_slice() {
                    ["lint", rule, start, end] => record.findings.push(Finding {
                        rule: (*rule).to_owned(),
                        start: position(start),
                        end: position(end),
                    }),

                    ["node", "AstStatClass", ..] => record.has_class = true,

                    ["node", "AstStatDeclareFunction", start, end] => {
                        let (start, end) = (position(start).0, position(end).0);

                        if start < end {
                            record.declaration_ends.insert(end);
                        }
                    }

                    _ => {}
                }
            }

            result.push(record);
        }
    }

    result
}

fn symbols() -> Symbols {
    let text =
        fs::read_to_string(Path::new(REFERENCE).join("globals.txt")).expect("oracle globals");

    let mut symbols = Symbols::default();

    for line in text.lines() {
        if let Some(name) = line.strip_prefix("value ") {
            symbols.globals.insert(name.to_owned());
        } else if let Some(name) = line.strip_prefix("type ") {
            symbols.types.insert(name.to_owned());
        }
    }

    symbols
}

fn line(source: &str, offset: usize) -> usize {
    source[..offset]
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count()
}

#[test]
fn luau_lints() {
    let shared: BTreeSet<&str> = rules()
        .filter(|rule| rule.starts_with(char::is_uppercase))
        .collect();

    let mut configuration = String::from("[lint]\npresets = [\"none\"]\n\n[lint.rules]\n");

    for rule in &shared {
        configuration.push_str(rule);
        configuration.push_str(" = { enabled = true }\n");
    }

    let configuration: Configuration = toml::from_str(&configuration).expect("lint configuration");

    let prepared =
        Prepared::new(&configuration.lint, configuration.check.mode).expect("lint settings");

    let symbols = symbols();
    let mut failures: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for record in records() {
        let Ok(source) =
            fs::read_to_string(Path::new(REFERENCE).join("sources").join(&record.name))
        else {
            continue;
        };

        let findings = match lint(&source, &prepared, &symbols) {
            Ok(findings) => findings,

            Err(error) => {
                failures
                    .entry("lint failed".to_owned())
                    .or_default()
                    .push(format!("{}: {error}", record.name));

                continue;
            }
        };

        let actual: BTreeSet<(String, usize)> = findings
            .into_iter()
            .map(|finding| (finding.rule, line(&source, finding.range.start)))
            .filter(|(rule, _)| !(record.has_class && CLASS_DEFECTS.contains(&rule.as_str())))
            .collect();

        let expected: BTreeSet<_> = record
            .findings
            .iter()
            .filter(|finding| {
                shared.contains(finding.rule.as_str()) && !record.is_luau_defect(&source, finding)
            })
            .map(|finding| (finding.rule.clone(), finding.start.0))
            .collect();

        for (rule, row) in expected
            .difference(&actual)
            .filter(|(rule, _)| !TYPED_RULES.contains(&rule.as_str()))
        {
            failures
                .entry(format!("{rule} missing"))
                .or_default()
                .push(format!("{}:{}", record.name, row + 1));
        }

        for (rule, row) in actual.difference(&expected) {
            failures
                .entry(format!("{rule} extra"))
                .or_default()
                .push(format!("{}:{}", record.name, row + 1));
        }
    }

    let report: Vec<String> = failures
        .iter()
        .map(|(group, locations)| {
            format!(
                "{}× {group}: {}",
                locations.len(),
                locations
                    .iter()
                    .take(2000)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
        .collect();

    assert!(
        failures.is_empty(),
        "lint disagreements with Luau:\n{}",
        report.join("\n")
    );
}
