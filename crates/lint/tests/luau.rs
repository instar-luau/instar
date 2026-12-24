//! Rules that share a name with Luau's own find the same code.

use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt::Write as _,
    path::Path,
};

use instar_fixtures::{Record, expect, records};
use instar_lint::{Options, Preset, Rule, Severity, Symbols, check};
use instar_syntax::File;

const TYPED: &[Rule] = &[
    Rule::DeprecatedApi,
    Rule::FormatString,
    Rule::TableOperations,
];

const CLASSLESS: &[Rule] = &[
    Rule::BuiltinGlobalWrite,
    Rule::GlobalUsedAsLocal,
    Rule::LocalShadow,
    Rule::UninitializedLocal,
    Rule::UnknownGlobal,
    Rule::UnusedVariable,
];

fn is_gap(record: &Record, rule: Rule, line: usize) -> bool {
    let text = record.text.lines().nth(line).unwrap_or_default();
    let text = text.trim_start();

    let has_class = record
        .facts("node")
        .any(|node| node.starts_with("AstStatClass "));

    match rule {
        _ if has_class && CLASSLESS.contains(&rule) => true,

        Rule::UnusedVariable => text.starts_with("export "),

        Rule::PlaceholderRead => text.starts_with("function _"),

        Rule::SameLineStatement => record.facts("node").any(|node| {
            node.strip_prefix("AstStatDeclareFunction ")
                .and_then(|range| range.split_once(' '))
                .and_then(|(_, end)| end.split_once(':'))
                .is_some_and(|(end, _)| end == line.to_string())
        }),

        _ => false,
    }
}

#[test]
fn findings_match() -> Result<(), Box<dyn Error>> {
    let mut options = Options::new(Preset::None);

    for rule in Rule::ALL {
        if !rule.luau().is_empty() {
            options.set(*rule, Some(Severity::Warning));
        }
    }

    options.unused.global_functions = true;

    let symbols = Symbols::default();
    let mut differences = BTreeMap::<String, Vec<String>>::new();
    let mut matches = 0;

    for record in records()? {
        let file = File::new(record.text.as_str());

        if !record.is_accepted || file.errors().next().is_some() {
            continue;
        }

        let Ok(findings) = check(&file, &options, &symbols) else {
            continue;
        };

        let line = |offset: usize| file.text()[..offset].matches('\n').count();

        let actual: BTreeSet<_> = findings
            .iter()
            .map(|finding| (finding.rule, line(finding.range.start)))
            .collect();

        let expected: BTreeSet<_> = record
            .facts("lint")
            .filter_map(|fact| {
                let (name, position) = fact.split_once(' ')?;
                let (line, _) = position.split_once(':')?;
                let rule = Rule::ALL.iter().find(|rule| rule.luau().contains(&name))?;

                Some((*rule, line.parse().ok()?))
            })
            .collect();

        matches += actual.intersection(&expected).count();

        for (rule, line) in actual.symmetric_difference(&expected) {
            let is_missing = expected.contains(&(*rule, *line));

            if is_gap(&record, *rule, *line) || is_missing && TYPED.contains(rule) {
                continue;
            }

            let kind = if is_missing { "missing" } else { "extra" };

            let text = record.text.lines().nth(*line).unwrap_or_default();

            differences
                .entry(format!("{kind} {}", rule.name()))
                .or_default()
                .push(format!("{}:{}: {}", record.name, line + 1, text.trim()));
        }
    }

    let mut output = format!("{matches} findings match\n");

    for (kind, places) in &differences {
        writeln!(output, "\n{} {kind}", places.len())?;

        for place in places {
            writeln!(output, "  {place}")?;
        }
    }

    expect(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/luau.txt"),
        &output,
    )
}
