//! What each rule reports and how its fixes change the code.

use std::{fmt::Write as _, fs, path::Path};

use datatest_stable::{Result, harness};
use instar_fixtures::{Note, annotate, expect};
use instar_lint::{Options, Preset, Rule, Severity, Symbols, check, fix};
use instar_syntax::{Edit, File, Mode};
use toml::{Table, Value};

fn options(settings: &Table) -> Result<Options> {
    let mut options = Options::new(Preset::None);

    for name in settings["rules"].as_array().ok_or("rules")? {
        let name = name.as_str().ok_or("rule")?;
        let rule = Rule::named(name)?;
        options.set(rule, Some(Severity::Warning));
    }

    let is_set = |name| settings.get(name).and_then(Value::as_bool) == Some(true);

    let reasons = |name| {
        settings
            .get(name)
            .and_then(Value::as_table)
            .into_iter()
            .flatten()
            .filter_map(|(name, reason)| Some((name.clone(), reason.as_str()?.to_owned())))
            .collect()
    };

    options.mode = match settings.get("mode").and_then(Value::as_str) {
        Some("strict") => Mode::Strict,
        Some("nocheck") => Mode::NoCheck,
        _ => Mode::NonStrict,
    };

    options.unused.parameters = is_set("parameters");
    options.unused.loop_variables = is_set("loop_variables");
    options.unused.global_functions = is_set("global_functions");
    options.mutated_tables_stay_local = is_set("mutated_tables_stay_local");
    options.restricted_globals = reasons("restricted_globals");
    options.restricted_paths = reasons("restricted_paths");

    Ok(options)
}

fn symbols(settings: &Table) -> Symbols {
    let mut symbols = Symbols::default();

    if let Some(declarations) = settings.get("declarations").and_then(Value::as_str) {
        symbols.declare(&File::new(declarations));
    }

    symbols
}

fn rules(input: &Path) -> Result<()> {
    let text = fs::read_to_string(input)?;
    let settings: Table = fs::read_to_string(input.with_file_name("settings.toml"))?.parse()?;
    let file = File::new(text.as_str());

    if let Some(error) = file.errors().next() {
        return Err(format!("syntax: {}", error.message).into());
    }

    let output = match check(&file, &options(&settings)?, &symbols(&settings)) {
        Ok(findings) => {
            let notes: Vec<_> = findings
                .iter()
                .map(|finding| Note {
                    range: finding.range.clone(),
                    message: format!("{}: {}", finding.rule.name(), finding.message),
                })
                .collect();

            let mut output = annotate(&text, &notes);

            for finding in &findings {
                for fix in fix(&file, finding) {
                    let safety = if fix.is_safe { "safe" } else { "manual" };

                    writeln!(output, "\n--- {} ({safety})", fix.title)?;

                    changes(&mut output, &text, &Edit::apply(&text, fix.edits))?;
                }
            }

            output
        }

        Err(error) => annotate(
            &text,
            &[Note {
                range: error.range,
                message: format!("error: {}", error.message),
            }],
        ),
    };

    expect(&input.with_file_name("output.txt"), &output)
}

fn changes(output: &mut String, before: &str, after: &str) -> Result<()> {
    let before: Vec<_> = before.lines().collect();
    let after: Vec<_> = after.lines().collect();

    let start = before
        .iter()
        .zip(&after)
        .take_while(|(before, after)| before == after)
        .count();

    let end = before[start..]
        .iter()
        .rev()
        .zip(after[start..].iter().rev())
        .take_while(|(before, after)| before == after)
        .count();

    for line in &before[start..before.len() - end] {
        writeln!(output, "- {line}")?;
    }

    for line in &after[start..after.len() - end] {
        writeln!(output, "+ {line}")?;
    }

    Ok(())
}

harness! {
    { test = rules, root = "tests/fixtures", pattern = r"input\.luau$" },
}
