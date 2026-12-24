use std::{
    collections::HashSet,
    env, io, mem,
    path::PathBuf,
    time::{Duration, Instant},
};

use eyre::{Result, WrapErr as _};
use instar_project::{Launch, Project};
use instar_syntax::File;
use instar_types::evaluate;
use rayon::ThreadPoolBuilder;

use super::{Report, runner::Runner, watcher::Watcher};

use crate::{
    arguments::{Operation, is_stdin},
    finding::Finding,
    output::{self, Terminal},
};

const STACK_SIZE: usize = 8 << 20;

const STDIN: &str = "stdin.luau";

pub(crate) fn run(operation: &Operation, terminal: &Terminal) -> Result<u8> {
    let options = operation.options();

    ThreadPoolBuilder::new()
        .num_threads(operation.jobs().map_or(0, usize::from))
        .stack_size(STACK_SIZE)
        .build_global()
        .wrap_err("Could not start threads.")?;

    let root = match &options.root {
        Some(root) => root.clone(),
        None => env::current_dir().wrap_err("Could not find the current folder.")?,
    };

    let launch = Launch {
        files: options.configuration.clone(),
        overrides: operation.overrides(),
        evaluate,
        is_shallow: false,
    };

    let mut project = Project::open(&root, launch)?;
    terminal.detail("Project", project.root().display());
    terminal.detail("Workers", rayon::current_num_threads());

    let stdin = if options.inputs.iter().any(|input| is_stdin(input)) {
        let text = io::read_to_string(io::stdin()).wrap_err("Could not read stdin.")?;
        let path = options.stdin_filepath.clone();
        let path = project.identify(&path.unwrap_or_else(|| PathBuf::from(STDIN)))?;
        project = project.edit(&path, Some(File::new(text)))?;

        Some(path)
    } else {
        None
    };

    let mut watcher = options
        .should_watch
        .then(|| Watcher::new(project.root(), Duration::from_millis(options.debounce)))
        .transpose()?;

    let mut runner = Runner::new(operation, stdin.clone());
    let mut previous = Report::default();
    let mut edited: HashSet<PathBuf> = HashSet::new();
    let mut started = Instant::now();
    let mut is_first = true;

    loop {
        tracing::debug!("Running the command.");

        let report = runner.run(&project, terminal).unwrap_or_else(|error| {
            Report::new(
                Vec::new(),
                vec![Finding::failure(error.as_ref())],
                Vec::new(),
            )
        });

        let is_news =
            is_first || report != previous || report.files.iter().any(|file| edited.contains(file));

        if is_news {
            output::publish(terminal, operation, &project, &report, stdin.as_ref())?;
            output::summarize(terminal, operation, &report, started);
        }

        let Some(watcher) = &mut watcher else {
            mem::forget(runner);

            return Ok(report.status(operation));
        };

        if is_news {
            terminal.watching();
        }

        let written: Vec<_> = report
            .changes
            .iter()
            .map(|change| change.path.clone())
            .collect();

        project = project.change(&written)?;

        for path in &written {
            project.contents(path)?;
        }

        previous = report;
        is_first = false;
        (project, edited, started) = next(watcher, &project, terminal)?;
    }
}

fn next(
    watcher: &mut Watcher,
    project: &Project,
    terminal: &Terminal,
) -> Result<(Project, HashSet<PathBuf>, Instant)> {
    let mut edited = HashSet::new();

    loop {
        edited.extend(watcher.wait(project)?);
        let started = Instant::now();
        let paths: Vec<_> = edited.iter().cloned().collect();
        tracing::debug!(?paths, "Files changed.");

        match project.change(&paths) {
            Ok(changed) if changed.is_same(project) => edited.clear(),

            Ok(changed) => {
                edited.retain(|path| changed.contents(path).ok() != project.contents(path).ok());

                return Ok((changed, edited, started));
            }

            Err(error) => output::failure(terminal, &Finding::failure(&error)),
        }
    }
}
