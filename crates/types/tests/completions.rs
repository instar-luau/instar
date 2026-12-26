//! Suggestions are the ones that the tests of Luau expect, in finished code and while editing it.

mod roblox;

use std::{error::Error, fmt::Write as _, fs, path::Path, sync::LazyLock};

use instar_fixtures::expect;
use instar_project::{Launch, Project, Purpose};
use instar_syntax::File;

use instar_types::{Checker, Fit, Monitor, Parentheses, Suggestion, Suggestions, evaluate};

use regex::Regex;
use roblox::Reflection;

const SETTINGS: &str =
    "roblox = false\ndefinitions = [\"suite.d.luau\"]\n\n[check]\nmode = \"strict\"\n";

const SUITES: [&str; 2] = ["Autocomplete", "FragmentAutocomplete"];

/// Parts of a test that decide what the ones after them are about.
static PARTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r#"(?s)\bcheck\(R"\((?<checked>.*?)\)"\)"#,
        r"|\bautocomplete\('(?<marker>\w)'\)",
        r#"|std::string (?<name>\w+) = R"\((?<text>.*?)\)";"#,
        r"|autocompleteFragmentIn(?<solver>\w+?)Solvers?\(\s*(?<before>\w+),\s*(?<after>\w+),\s*'(?<cursor>\w)'",
        r"|CHECK\w*\((?<condition>[^;]*?)\);",
    ))
    .expect("pattern")
});

/// Types that every test of a suite can use.
static DECLARED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)fakeVecDecl = R"\((?<text>.*?)\)""#).expect("pattern"));

static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"entryMap(?:\.count\(|\.at\(|\[)"(?<label>(?:[^"\\]|\\.)*)""#).expect("pattern")
});

static VALUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:TypeCorrectKind|ParenthesesRecommendation)::(?<value>\w+)").expect("pattern")
});

struct Case {
    test: String,
    before: String,
    after: String,
    offset: usize,
    conditions: Vec<Condition>,
}

#[derive(Debug)]
enum Condition {
    Empty(bool),
    Label(String, bool),
    Fit(String, Fit),
    Parentheses(String, Parentheses),
}

impl Condition {
    fn new(text: &str) -> Option<Self> {
        let is_negated = text.starts_with('!');

        if text.contains("entryMap.empty()") {
            return Some(Self::Empty(!is_negated));
        }

        let label = LABEL.captures(text)?["label"]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\");

        let Some(value) = VALUE.captures(text) else {
            let is_absent = is_negated
                || text.contains("== 0")
                || text.starts_with("0,")
                || text.ends_with(", 0");

            return text
                .contains("entryMap.count(")
                .then_some(Self::Label(label, !is_absent));
        };

        Some(match &value["value"] {
            "None" if text.contains("TypeCorrectKind") => Self::Fit(label, Fit::None),
            "Correct" => Self::Fit(label, Fit::Value),
            "CorrectFunctionResult" => Self::Fit(label, Fit::Result),
            "CursorAfter" => Self::Parentheses(label, Parentheses::After),
            "CursorInside" => Self::Parentheses(label, Parentheses::Inside),
            _ => Self::Parentheses(label, Parentheses::None),
        })
    }

    fn is_met(&self, found: &Suggestions) -> bool {
        let entry = |label: &str| found.entries.iter().find(|entry| entry.label == label);

        let has =
            |label: &str, is_met: &dyn Fn(&Suggestion) -> bool| entry(label).is_some_and(is_met);

        match self {
            Self::Empty(is_empty) => found.entries.is_empty() == *is_empty,
            Self::Label(label, is_present) => entry(label).is_some() == *is_present,
            Self::Fit(label, Fit::None) => entry(label).is_none_or(|entry| entry.fit == Fit::None),
            Self::Fit(label, fit) => has(label, &|entry| entry.fit == *fit),

            Self::Parentheses(label, parentheses) => {
                has(label, &|entry| entry.parentheses == *parentheses)
            }
        }
    }
}

fn is_comparable(test: &str) -> bool {
    let is_unreleased = |flag: &str| flag.starts_with("Debug") || flag.contains("Experimental");

    let has_unreleased = test
        .split("{FFlag::")
        .skip(1)
        .filter_map(|flag| flag.split_once('}')?.0.split_once(", "))
        .any(|(name, value)| value == "true" && is_unreleased(name));

    let has_solvers = test.contains("if (FFlag::DebugLuauForceOldSolver")
        || test.contains("if (!FFlag::DebugLuauForceOldSolver");

    let has_globals = [
        "loadDefinition",
        "addGlobalBinding",
        "ExternTypeFixture",
        "ScopedFastInt",
    ]
    .iter()
    .any(|name| test.contains(name));

    !has_unreleased && !has_solvers && !has_globals
}

fn cases(suite: &str, output: &mut Vec<Case>) {
    let tests = suite
        .split("\nTEST_CASE_FIXTURE(")
        .skip(1)
        .filter(|test| is_comparable(test));

    for test in tests {
        let name = test.split('"').nth(1).unwrap_or_default();
        let mut sources = Vec::new();
        let mut checked = "";
        let mut case = None;

        for part in PARTS.captures_iter(test) {
            let text = |name| part.name(name).map(|found| found.as_str());

            if let Some(text) = text("checked") {
                checked = text;
                output.extend(case.take());
            } else if let Some(marker) = text("marker") {
                output.extend(case.take());
                case = prepare(name, checked, checked, marker);
            } else if let (Some(name), Some(text)) = (text("name"), text("text")) {
                sources.push((name, text));
            } else if let (Some(before), Some(after), Some(cursor)) =
                (text("before"), text("after"), text("cursor"))
            {
                output.extend(case.take());

                let find = |wanted| sources.iter().rev().find(|(name, _)| *name == wanted);

                if &part["solver"] != "Old"
                    && let (Some((_, before)), Some((_, after))) = (find(before), find(after))
                {
                    case = prepare(name, before, after, cursor);
                }
            } else if let (Some(text), Some(case)) = (text("condition"), &mut case) {
                case.conditions.extend(Condition::new(text));
            }
        }

        output.extend(case);
    }
}

fn prepare(test: &str, before: &str, after: &str, marker: &str) -> Option<Case> {
    let (after, markers) = clean(after);
    let (_, offset) = *markers.iter().find(|(name, _)| marker.starts_with(*name))?;

    Some(Case {
        test: test.to_owned(),
        before: clean(before).0,
        after,
        offset,
        conditions: Vec::new(),
    })
}

fn clean(text: &str) -> (String, Vec<(char, usize)>) {
    let mut output = String::new();
    let mut markers = Vec::new();
    let mut characters = text.chars();

    while let Some(character) = characters.next() {
        if character != '@' {
            output.push(character);
        } else if output.ends_with('\\') {
            output.pop();
            output.push('@');
        } else {
            markers.extend(characters.next().map(|marker| (marker, output.len())));
        }
    }

    (output, markers)
}

#[test]
fn suggestions_match() -> Result<(), Box<dyn Error>> {
    let folder = tempfile::tempdir()?;
    let root = folder.path().canonicalize()?;
    fs::write(root.join("instar.toml"), SETTINGS)?;

    let mut found_cases = Vec::new();

    for suite in SUITES {
        let path = format!("vendor/luau/tests/{suite}.test.cpp");
        let suite = fs::read_to_string(path)?.replace("\r\n", "\n");
        cases(&suite, &mut found_cases);

        if let Some(declared) = DECLARED.captures(&suite) {
            fs::write(root.join("suite.d.luau"), &declared["text"])?;
        }
    }

    found_cases.retain(|case| !case.conditions.is_empty());

    let path = |position| root.join(format!("case{position}.luau"));

    for (position, case) in found_cases.iter().enumerate() {
        fs::write(path(position), &case.before)?;
    }

    let mut project = Project::open(
        &root,
        Launch {
            files: Vec::new(),
            overrides: Vec::new(),
            evaluate,
            is_shallow: false,
        },
    )?;

    let assets = Reflection::new()?;
    let files = project.select(&[], Purpose::Check)?;
    let mut checker = Checker::new(true);
    checker.check(&project, &assets, &files, &Monitor::default())?;
    let view = checker.view()?.ok_or("no view")?;

    let mut matches = 0;
    let mut output = String::new();

    for (position, case) in found_cases.iter().enumerate() {
        let path = path(position);
        project = project.edit(&path, Some(File::new(case.after.as_str())))?;

        let cursors = view.at(&project, &assets, &path, case.offset)?;
        let found = cursors.first().ok_or("unchecked file")?.suggest()?;

        for condition in &case.conditions {
            if condition.is_met(&found) {
                matches += 1;
                continue;
            }

            let start = case.after[..case.offset]
                .rfind('\n')
                .map_or(0, |end| end + 1);

            let line = case.after[start..].lines().next().unwrap_or_default();

            writeln!(output, "{}: {condition:?}\n  {}", case.test, line.trim())?;
        }
    }

    expect(
        Path::new("tests/fixtures/completions.txt"),
        &format!("{matches} expectations match\n\n{output}"),
    )
}
