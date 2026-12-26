//! Files are as valid as in released Luau, and get the same warnings.

mod roblox;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    error::Error,
    fmt::Write as _,
    fs,
    path::Path,
};

use instar_fixtures::{Record, expect, records};
use instar_lint::{Rule, Symbols, check, typed};
use instar_project::{Launch, Project, Purpose};
use instar_syntax::File;
use instar_types::{Checker, Kind, Monitor, evaluate};
use roblox::Reflection;

const SETTINGS: &str = r#"
roblox = false

[lint]
preset = "all"
unused_variable = { level = "warn", global_functions = true }
"#;

fn is_released(record: &Record) -> bool {
    record.is_accepted
        && !record
            .facts("node")
            .any(|node| node.starts_with("AstStatClass ") || node.starts_with("AstStatDeclare"))
}

#[test]
fn warnings_match() -> Result<(), Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    let root = folder.path().canonicalize()?;
    fs::write(root.join("instar.toml"), SETTINGS)?;

    let records: HashMap<_, _> = records()?
        .into_iter()
        .enumerate()
        .map(|(position, record)| (root.join(format!("file{position}.luau")), record))
        .collect();

    for (path, record) in &records {
        fs::write(path, &record.text)?;
    }

    let project = Project::open(
        &root,
        Launch {
            files: Vec::new(),
            overrides: Vec::new(),
            evaluate,
            is_shallow: false,
        },
    )?;

    let files = project.select(&[], Purpose::Check)?;

    let outcome =
        Checker::new(false).check(&project, &Reflection::new()?, &files, &Monitor::default())?;

    let mut reports: HashMap<_, Vec<_>> = HashMap::new();
    let mut invalid = HashSet::new();

    for finding in outcome.findings {
        match finding.kind {
            Kind::Syntax => {
                invalid.insert(finding.path);
            }

            Kind::Lint(rule) => {
                let range = finding.range();

                reports
                    .entry(finding.path)
                    .or_default()
                    .push((rule, range, finding.message));
            }

            Kind::Luau(_) => {}
        }
    }

    let symbols = Symbols::default();
    let mut differences = BTreeMap::<_, Vec<_>>::new();
    let mut matches = 0;

    for path in &files {
        let record = &records[path];

        assert_eq!(
            !invalid.contains(path),
            is_released(record),
            "{}",
            record.name
        );

        if !is_released(record) {
            continue;
        }

        let file = project.file(path)?;
        let settings = project.settings(path)?;

        let Ok(mut findings) = check(&file, &settings.lint, &symbols) else {
            continue;
        };

        let reports = reports.remove(path).unwrap_or_default();
        findings.extend(typed(&file, &settings.lint, &symbols, reports).unwrap_or_default());

        let actual: BTreeSet<_> = findings
            .iter()
            .filter(|finding| !finding.rule.luau().is_empty())
            .map(|finding| place(&file, finding.rule, finding.range.start))
            .collect();

        let expected: BTreeSet<_> = record.facts("lint").filter_map(expected).collect();

        matches += actual.intersection(&expected).count();

        for difference in actual.symmetric_difference(&expected) {
            let (rule, line, column) = difference;
            let is_missing = expected.contains(difference);
            let text = record.text.lines().nth(*line).unwrap_or_default();

            differences
                .entry((if is_missing { "missing" } else { "extra" }, rule.name()))
                .or_default()
                .push(format!(
                    "{}:{}:{}: {}",
                    record.name,
                    line + 1,
                    column + 1,
                    text.trim()
                ));
        }
    }

    let mut output = format!("{matches} warnings match\n");

    for ((kind, rule), places) in &mut differences {
        places.sort_unstable();
        writeln!(output, "\n{} {kind} {rule}", places.len())?;

        for place in places {
            writeln!(output, "  {place}")?;
        }
    }

    expect(Path::new("tests/fixtures/lints.txt"), &output)
}

fn place(file: &File, rule: Rule, offset: usize) -> (Rule, usize, usize) {
    let before = &file.text()[..offset];
    let line = before.matches('\n').count();
    let column = before.len() - before.rfind('\n').map_or(0, |end| end + 1);

    (rule, line, column)
}

fn expected(fact: &str) -> Option<(Rule, usize, usize)> {
    let (name, position) = fact.split_once(' ')?;
    let (start, _) = position.split_once(' ')?;
    let (line, column) = start.split_once(':')?;

    Some((
        Rule::from_luau(name)?,
        line.parse().ok()?,
        column.parse().ok()?,
    ))
}
