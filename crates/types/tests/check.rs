//! Mistakes that Luau finds in projects kept in files.

mod roblox;

use std::{fmt::Write as _, fs, path::Path};

use datatest_stable::{Result, harness};
use instar_fixtures::{Note, annotate, expect};
use instar_project::{Launch, Project, Purpose};
use instar_types::{Checker, Monitor, evaluate};
use roblox::Reflection;

fn cases(input: &Path) -> Result<()> {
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

    let files = project.select(&[], Purpose::Check)?;

    let outcome =
        Checker::new(false).check(&project, &Reflection::new()?, &files, &Monitor::default())?;

    let mut output = String::new();

    for path in outcome
        .findings
        .chunk_by(|left, right| left.path == right.path)
    {
        let file = &path[0].path;
        let text = fs::read_to_string(file)?;

        let notes: Vec<_> = path
            .iter()
            .map(|finding| Note {
                range: finding.range(),
                message: finding.message.replace('\n', " "),
            })
            .collect();

        let name = file
            .strip_prefix(project.root())?
            .to_string_lossy()
            .replace('\\', "/");

        output.push_str(&name);
        output.push('\n');
        output.push_str(&annotate(&text, &notes));
        output.push('\n');
    }

    for problem in project.problems() {
        let file = problem.path.as_deref().unwrap_or(project.root());

        writeln!(
            output,
            "{}: {}",
            file.strip_prefix(project.root())?.display(),
            problem.message
        )?;
    }

    for failure in &outcome.failures {
        output.push_str(
            &failure
                .to_string()
                .replace(&project.root().display().to_string(), ""),
        );

        output.push('\n');
    }

    expect(&directory.join("output.txt"), &output)
}

harness! {
    { test = cases, root = "tests/fixtures/cases", pattern = r"input\.luau$" },
}
