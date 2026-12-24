//! What projects kept in files contain, and how their settings are read.

use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

use datatest_stable::{Result, harness};
use instar_fixtures::{Note, annotate, expect};
use instar_lint::Rule;

use instar_project::{Classes, Error, Evaluate, Launch, Problem, Project, Purpose};
use instar_syntax::{File, string};
use serde::Deserialize;
use serde_json::{Map, Value};
use vermis::tree::{NodeIndex, NodeKind, Tree};

struct Reflection;

impl Classes for Reflection {
    fn is_service(&self, class: &str) -> bool {
        matches!(
            class,
            "ReplicatedStorage" | "ServerScriptService" | "StarterPlayer" | "Workspace"
        )
    }

    fn has_member(&self, class: &str, name: &str) -> bool {
        name == "Name" || (class == "DataModel" && name == "Workspace")
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Case {
    inputs: Vec<PathBuf>,
    files: Vec<PathBuf>,
    overrides: Vec<String>,
    paths: Vec<String>,
}

fn evaluate(name: &str, text: &str) -> std::result::Result<Value, String> {
    fn value(tree: &Tree<'_>, node: NodeIndex) -> Option<Value> {
        let text = |node| Some(String::from_utf8_lossy(tree.text(node)).into_owned());

        match tree.node(node).kind() {
            NodeKind::String { .. } => Some(
                String::from_utf8(string(tree, node)?.into_owned())
                    .ok()?
                    .into(),
            ),

            NodeKind::Table { fields, .. } => {
                let mut table = Map::new();
                let mut list = Vec::new();

                for entry in tree.list(fields) {
                    let children: Vec<_> = tree.node(entry.node).children().collect();

                    match children.as_slice() {
                        [key, item] => {
                            table.insert(text(*key)?, value(tree, *item)?);
                        }

                        [item] => list.push(value(tree, *item)?),
                        _ => return None,
                    }
                }

                Some(if list.is_empty() {
                    table.into()
                } else {
                    list.into()
                })
            }

            _ => serde_json::from_str(&text(node)?).ok(),
        }
    }

    let file = File::new(text);
    let tree = file.tree();

    tree.nodes()
        .find_map(|node| match tree.node(node).kind() {
            NodeKind::Return { values, .. } => value(tree, tree.list(values).first()?.node),
            _ => None,
        })
        .ok_or_else(|| format!("`{name}` returns no constant table."))
}

fn open(directory: &Path) -> Result<(Project, Case)> {
    let case = directory.join("case.toml");

    let case = if case.exists() {
        toml::from_str(&fs::read_to_string(case)?)?
    } else {
        Case::default()
    };

    let launch = Launch {
        files: case.files.clone(),
        overrides: case.overrides.clone(),
        evaluate: evaluate as Evaluate,
        is_shallow: false,
    };

    Ok((Project::open(directory, launch)?, case))
}

fn relative(project: &Project, path: &Path) -> String {
    let path = path.strip_prefix(project.root()).unwrap_or(path);

    path.to_string_lossy().replace('\\', "/")
}

fn describe(project: &Project, problems: &[Problem]) -> Result<String> {
    let mut output = String::new();

    for problem in problems {
        match &problem.path {
            Some(path) => {
                let text = fs::read_to_string(path)?;

                let note = Note {
                    range: problem.range.clone(),
                    message: problem.message.clone(),
                };

                write!(
                    output,
                    "{}\n{}",
                    relative(project, path),
                    annotate(&text, &[note])
                )?;
            }

            None => writeln!(output, "{}", problem.message)?,
        }
    }

    Ok(output)
}

fn instances(output: &Path) -> Result<()> {
    let directory = output.parent().ok_or("fixture directory")?;
    let (project, _) = open(directory)?;
    let mut trees = Vec::new();

    for path in project_files(&project, directory)? {
        for module in project.modules(&path)? {
            trees.extend(module.location.map(|location| location.tree));
        }
    }

    trees.dedup();

    assert_eq!(
        trees.len(),
        1,
        "{}",
        describe(&project, &project.problems())?
    );

    let mut depths = Vec::new();
    let mut actual = String::new();

    for instance in trees[0].instances() {
        let depth = instance.parent.map_or(0, |parent| depths[parent] + 1);
        depths.push(depth);

        write!(
            actual,
            "{:width$}{}: {}",
            "",
            instance.name,
            instance.class,
            width = 2 * depth
        )?;

        if let Some(source) = &instance.source {
            write!(actual, " {}", relative(&project, source))?;
        }

        actual.push('\n');
    }

    expect(output, &actual)
}

fn project_files(project: &Project, directory: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();

    for entry in fs::read_dir(directory)? {
        let path = entry?.path();

        if path.is_dir() {
            files.extend(project_files(project, &path)?);
        } else {
            files.push(project.identify(&path.canonicalize()?)?);
        }
    }

    files.sort();

    Ok(files)
}

fn imports(input: &Path) -> Result<()> {
    let directory = input
        .ancestors()
        .find(|directory| {
            directory
                .parent()
                .is_some_and(|name| name.ends_with("imports"))
        })
        .ok_or("fixture directory")?;

    let (project, _) = open(directory)?;
    let input = project.identify(&input.canonicalize()?)?;
    let file = project.file(&input)?;
    let mut notes: Vec<Note> = Vec::new();

    for module in project.modules(&input)? {
        for import in project.imports(&module, &Reflection)? {
            let target = import.module.map_or_else(
                || "nothing".to_owned(),
                |module| relative(&project, &module.path),
            );

            match notes.iter_mut().find(|note| note.range == import.range) {
                Some(note) => {
                    if !note.message.split(", ").any(|known| known == target) {
                        note.message = format!("{}, {target}", note.message);
                    }
                }

                None => notes.push(Note {
                    range: import.range,
                    message: target,
                }),
            }
        }
    }

    let mut output = annotate(file.text(), &notes);

    writeln!(
        output,
        "\n{}",
        if project.is_roblox(&input)? {
            "Roblox"
        } else {
            "Luau"
        }
    )?;

    let routes = project.routes(&input)?;

    for path in project_files(&project, directory)? {
        if path == input || !instar_project::is_source(&path) {
            continue;
        }

        writeln!(output, "\n{}", relative(&project, &path))?;
        let route = routes.path(&path)?;
        writeln!(output, "  {}", route.as_deref().unwrap_or("no path"))?;

        if let Some(expression) = routes.expression(&path, &Reflection) {
            writeln!(output, "  {expression}")?;
        }

        if !routes.is_reachable(&path) {
            writeln!(output, "  runs on the other side")?;
        }
    }

    output.push_str(&describe(&project, &project.problems())?);

    expect(&directory.join("output.txt"), &output)
}

fn settings(input: &Path) -> Result<()> {
    let directory = input.parent().ok_or("fixture directory")?;
    let (project, _) = open(directory)?;
    let mut actual = String::new();

    for path in project_files(&project, directory)? {
        if !path.ends_with("input.luau") {
            continue;
        }

        let settings = project.settings(&path)?;
        let format = &settings.format;
        let environment = &settings.environment;
        writeln!(actual, "{}", relative(&project, &path))?;

        writeln!(
            actual,
            "  {}, {:?} {}, {:?}, {:?}",
            format.width,
            format.indentation,
            format.indent_width,
            format.line_ending,
            format.quotes
        )?;

        writeln!(
            actual,
            "  {:?}, globals {:?}, flags {:?}",
            settings.lint.mode, environment.globals, settings.flags
        )?;

        writeln!(
            actual,
            "  roblox {:?}, security {:?}",
            environment.roblox, environment.security
        )?;

        for rule in [Rule::UnusedVariable, Rule::PreferConst, Rule::DivideByZero] {
            writeln!(
                actual,
                "  {} {:?}",
                rule.name(),
                settings.lint.severity(rule)
            )?;
        }
    }

    actual.push_str(&describe(&project, &project.problems())?);

    expect(&directory.join("output.txt"), &actual)
}

fn selection(case: &Path) -> Result<()> {
    let directory = case.parent().ok_or("fixture directory")?;
    let (project, case) = open(directory)?;
    let mut output = String::new();

    for purpose in [
        Purpose::Check,
        Purpose::Format,
        Purpose::Lint,
        Purpose::Import,
        Purpose::Own,
    ] {
        writeln!(output, "{purpose:?}")?;

        match project.select(&case.inputs, purpose) {
            Ok(files) => {
                for file in files {
                    writeln!(output, "  {}", relative(&project, &file))?;
                }
            }

            Err(Error::Path { path, reason }) => {
                writeln!(output, "  {}: {reason}", relative(&project, &path))?;
            }

            Err(error) => return Err(error.into()),
        }
    }

    output.push_str(&describe(&project, &project.problems())?);

    expect(&directory.join("output.txt"), &output)
}

fn importable(settings: &Path) -> Result<()> {
    let directory = settings.parent().ok_or("fixture directory")?;
    let (project, _) = open(directory)?;
    let mut output = String::new();

    for module in project.importable()?.iter() {
        writeln!(output, "{}", relative(&project, &module.path))?;

        if module.is_dependency {
            writeln!(output, "  dependency")?;
        }

        if let Some(boundary) = &module.boundary {
            writeln!(output, "  private to {}", relative(&project, boundary))?;
        }
    }

    output.push_str(&describe(&project, &project.problems())?);

    expect(&directory.join("output.txt"), &output)
}

fn completion(case: &Path) -> Result<()> {
    let directory = case.parent().ok_or("fixture directory")?;
    let (project, case) = open(directory)?;
    let input = project.identify(&directory.join("source/input.luau").canonicalize()?)?;
    let mut output = String::new();

    for module in project.modules(&input)? {
        let navigator = project.navigator();

        for alias in navigator.aliases(&module)? {
            writeln!(output, "@{alias}")?;
        }

        for path in &case.paths {
            writeln!(output, "\n{path}")?;

            for suggestion in navigator.suggestions(&module, path)? {
                let target = suggestion.module.map_or_else(
                    || "folder".to_owned(),
                    |module| relative(&project, &module.path),
                );

                writeln!(output, "  {}: {target}", suggestion.name)?;
            }
        }
    }

    output.push_str(&describe(&project, &project.problems())?);

    expect(&directory.join("output.txt"), &output)
}

harness! {
    { test = instances, root = "tests/fixtures/instances", pattern = r"output\.txt$" },
    { test = imports, root = "tests/fixtures/imports", pattern = r"input\.luau$" },
    { test = settings, root = "tests/fixtures/settings", pattern = r"^[^/]+/(input\.luau)$" },
    { test = importable, root = "tests/fixtures/importable", pattern = r"^[^/]+/instar\.toml$" },
    { test = completion, root = "tests/fixtures/completion", pattern = r"case\.toml$" },
    { test = selection, root = "tests/fixtures/selection", pattern = r"case\.toml$" },
}
