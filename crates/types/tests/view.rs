//! Answers about code in projects kept in files.
//!
//! Each `$` is a cursor. An `edited.luau` replaces the text of `input.luau` after the check.

mod roblox;

use std::{
    collections::HashSet,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    slice,
};

use datatest_stable::{Result, harness};
use instar_fixtures::{Note, annotate, expect};
use instar_project::{Launch, Project, Purpose};
use instar_syntax::File;

use instar_types::{
    Checker, Context, Cursor, Description, Fit, HintKind, Monitor, Parentheses, View, evaluate,
};

use roblox::Reflection;

struct Setup {
    project: Project,
    assets: Reflection,
    view: View,
    path: PathBuf,
    text: String,
    cursors: Vec<usize>,
}

impl Setup {
    fn new(input: &Path) -> Result<Self> {
        let directory = input.parent().ok_or("fixture directory")?;

        let project = Project::open(
            directory,
            Launch {
                files: Vec::new(),
                overrides: Vec::new(),
                evaluate,
                is_shallow: false,
            },
        )?;

        let assets = Reflection::new()?;
        let path = project.root().join("input.luau");
        let (text, cursors) = split(&fs::read_to_string(input)?);
        let mut project = project.edit(&path, Some(File::new(text.as_str())))?;
        let files = project.select(slice::from_ref(&path), Purpose::Check)?;
        let mut checker = Checker::new(true);

        checker.check(&project, &assets, &files, &Monitor::default())?;

        let view = checker.view()?.ok_or("no view")?;
        let edited = directory.join("edited.luau");
        let mut shown = (text, cursors);

        if edited.exists() {
            shown = split(&fs::read_to_string(edited)?);
            project = project.edit(&path, Some(File::new(shown.0.as_str())))?;
        }

        Ok(Self {
            project,
            assets,
            view,
            path,
            text: shown.0,
            cursors: shown.1,
        })
    }

    fn cursor(&self, offset: usize) -> Result<Cursor<'_>> {
        Ok(self
            .view
            .at(&self.project, &self.assets, &self.path, offset)?
            .into_iter()
            .next()
            .ok_or("unchecked file")?)
    }
}

fn split(text: &str) -> (String, Vec<usize>) {
    let mut parts = String::new();
    let mut cursors = Vec::new();

    for part in text.split('$') {
        parts.push_str(part);
        cursors.push(parts.len());
    }

    cursors.pop();

    (parts, cursors)
}

fn summary(project: &Project, found: &Description) -> Result<String> {
    let mut output = found.text.replace('\n', "\u{23ce}");

    if !found.arguments.is_empty() {
        write!(output, " <{}>", found.arguments.join(", "))?;
    }

    if !found.owner.is_empty() {
        write!(output, " in {}", found.owner)?;
    }

    if !found.documentation.is_empty() {
        write!(output, " {}", found.documentation)?;
    }

    if let Some(declaration) = &found.declaration {
        let file = declaration
            .path
            .file_name()
            .map_or_else(|| Path::new(""), Path::new);

        let path = declaration
            .path
            .strip_prefix(project.root())
            .unwrap_or(file);

        write!(output, " {}:{:?}", path.display(), declaration.range)?;
    }

    for (is_set, name) in [
        (found.is_function, "function"),
        (found.is_method, "method"),
        (found.is_namespace, "namespace"),
    ] {
        if is_set {
            write!(output, " [{name}]")?;
        }
    }

    Ok(output)
}

fn describe(input: &Path) -> Result<()> {
    let setup = Setup::new(input)?;
    let mut notes = Vec::new();

    for offset in &setup.cursors {
        let found = setup.cursor(*offset)?.describe()?;

        notes.push(Note {
            range: found
                .as_ref()
                .map_or(*offset..*offset, |found| found.range.clone()),
            message: found.map_or(Ok("nothing".to_owned()), |found| {
                summary(&setup.project, &found)
            })?,
        });
    }

    finish(input, &annotate(&setup.text, &notes))
}

fn suggest(input: &Path) -> Result<()> {
    let setup = Setup::new(input)?;
    let file = File::new(setup.text.as_str());
    let mut output = String::new();

    let declared: HashSet<_> = file
        .names()
        .bindings()
        .filter_map(|(_, binding)| Some(&file.text()[file.node(binding.name?)]))
        .collect();

    for offset in &setup.cursors {
        let line = setup.text[..*offset].matches('\n').count() + 1;
        let cursor = setup.cursor(*offset)?;
        let found = cursor.suggest()?;

        writeln!(output, "{line}: {:?}", found.context)?;

        let is_long = matches!(found.context, Context::Expression | Context::Statement);

        for entry in found.entries {
            let detail = cursor.detail(&entry.label)?;

            let is_declared = declared.contains(entry.label.as_str());

            if is_long && !is_declared && entry.fit == Fit::None {
                continue;
            }

            write!(output, "  {} {:?}", entry.label, entry.kind)?;

            if !entry.insertion.is_empty() {
                write!(output, " inserts {:?}", entry.insertion)?;
            }

            if entry.parentheses != Parentheses::None {
                write!(output, " parentheses {:?}", entry.parentheses)?;

                if !entry.parameters.is_empty() {
                    write!(output, " ({})", entry.parameters.join(", "))?;
                }
            }

            if entry.fit != Fit::None {
                write!(output, " fits {:?}", entry.fit)?;
            }

            for (is_set, name) in [
                (entry.is_method, "method"),
                (entry.is_deprecated, "deprecated"),
                (entry.needs_colon, "colon"),
            ] {
                if is_set {
                    write!(output, " [{name}]")?;
                }
            }

            if let Some(detail) = detail {
                write!(output, ": {}", summary(&setup.project, &detail)?)?;
            }

            output.push('\n');
        }
    }

    finish(input, &output)
}

fn signatures(input: &Path) -> Result<()> {
    let setup = Setup::new(input)?;
    let mut output = String::new();

    for offset in &setup.cursors {
        let line = setup.text[..*offset].matches('\n').count() + 1;

        writeln!(output, "{line}:")?;

        for found in setup.cursor(*offset)?.signatures()? {
            let parameters: Vec<_> = found
                .parameters
                .iter()
                .map(|parameter| format!("{}: {}", parameter.name, parameter.text))
                .collect();

            writeln!(
                output,
                "  {}<{}>({}) -> {} {} {}{}",
                &setup.text[found.start..*offset],
                found.generics.join(", "),
                parameters.join(", "),
                found.returns,
                found.documentation,
                found.key,
                if found.is_chosen { " [chosen]" } else { "" }
            )?;
        }
    }

    finish(input, &output)
}

fn hints(input: &Path) -> Result<()> {
    let setup = Setup::new(input)?;
    let mut hints = setup.view.hints(&setup.project, &setup.path)?;
    hints.sort_by_key(|hint| hint.offset);

    let mut output = setup.text;

    for hint in hints.iter().rev() {
        let text = match hint.kind {
            HintKind::Type => format!("[: {}]", hint.text),
            HintKind::Return => format!("[-> {}]", hint.text),
            HintKind::Parameter => format!("[{} =]", hint.name),
            _ => return Err("unknown hint".into()),
        };

        output.insert_str(hint.offset, &text);
    }

    finish(input, &output)
}

fn finish(input: &Path, output: &str) -> Result<()> {
    let directory = input.parent().ok_or("fixture directory")?;

    expect(&directory.join("output.txt"), output)
}

harness! {
    { test = describe, root = "tests/fixtures/describe", pattern = r"input\.luau$" },
    { test = suggest, root = "tests/fixtures/suggest", pattern = r"input\.luau$" },
    { test = signatures, root = "tests/fixtures/signatures", pattern = r"input\.luau$" },
    { test = hints, root = "tests/fixtures/hints", pattern = r"input\.luau$" },
}
