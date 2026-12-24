use std::{
    env,
    fmt::Write as _,
    io::{self, Write as _},
    path::Path,
};

use console::style;
use eyre::{Result, WrapErr as _};
use instar_project::{Cause, Explanation, Launch, Origin, Project, Purpose};
use instar_types::evaluate;

use super::{
    arguments::Settings,
    finding::Finding,
    output::{self, Terminal, relative},
};

pub(crate) fn run(options: &Settings, terminal: &Terminal) -> Result<u8> {
    let root = match &options.root {
        Some(root) => root.clone(),
        None => env::current_dir().wrap_err("Could not find the current folder.")?,
    };

    let launch = Launch {
        files: options.configuration.clone(),
        overrides: options.set.clone(),
        evaluate,
        is_shallow: false,
    };

    let project = Project::open(&root, launch)?;
    let explanation = project.explain(&options.input)?;

    let problems: Vec<_> = project
        .problems()
        .into_iter()
        .filter(|problem| matches!(problem.origin, Origin::Settings | Origin::Luau))
        .collect();

    let has_problems = !problems.is_empty();

    for problem in problems {
        output::failure(terminal, &Finding::problem(&project, problem));
    }

    io::stdout()
        .lock()
        .write_all(text(project.root(), &explanation).as_bytes())
        .wrap_err("Could not write to stdout.")?;

    Ok(if has_problems { 2 } else { 0 })
}

fn text(root: &Path, explanation: &Explanation) -> String {
    let mut output = String::new();

    for exclusion in &explanation.exclusions {
        let actions: Vec<_> = exclusion
            .purposes
            .iter()
            .filter_map(|purpose| action(*purpose))
            .collect();

        writeln!(
            output,
            "{} {} because of `{}` {}",
            style("Not").yellow().bold(),
            list(&actions),
            exclusion.pattern,
            match &exclusion.cause {
                Cause::File(path) => format!("in {}", relative(root, path).display()),
                _ => "on the command line".to_owned(),
            }
        )
        .expect("writing to a string failed");
    }

    if !explanation.exclusions.is_empty() {
        output.push('\n');
    }

    let width = |lengths: &mut dyn Iterator<Item = usize>| lengths.max().unwrap_or_default();
    let entries = &explanation.entries;
    let names = width(&mut entries.iter().map(|entry| entry.name.chars().count()));
    let values = width(&mut entries.iter().map(|entry| entry.value.chars().count()));

    for entry in entries {
        let name = format!("{:names$}", entry.name);
        let value = format!("{:values$}", entry.value);
        let cause = style(cause(root, &entry.cause)).dim();

        writeln!(output, "{} = {value}  {cause}", style(name).cyan())
            .expect("writing to a string failed");
    }

    output
}

fn action(purpose: Purpose) -> Option<&'static str> {
    match purpose {
        Purpose::Check => Some("checked"),
        Purpose::Lint => Some("linted"),
        Purpose::Format => Some("formatted"),
        Purpose::Import => Some("suggested"),
        Purpose::Index | Purpose::Own => None,
    }
}

fn list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [item] => (*item).to_owned(),
        [first, second] => format!("{first} or {second}"),
        [items @ .., last] => format!("{}, or {last}", items.join(", ")),
    }
}

fn cause(root: &Path, cause: &Cause) -> String {
    match cause {
        Cause::Default => "default".to_owned(),
        Cause::File(path) => relative(root, path).display().to_string(),
        Cause::Launch => "command line".to_owned(),
        Cause::Comment => "comment in the file".to_owned(),
        Cause::Code => "matches the code".to_owned(),
    }
}
