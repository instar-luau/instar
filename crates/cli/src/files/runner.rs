use std::path::PathBuf;

use eyre::Result;
use instar_assets::Library;
use instar_project::{Origin, Project, Purpose};
use instar_types::{Checker, Monitor};
use rayon::iter::{IntoParallelRefIterator as _, ParallelIterator as _};

use super::{Report, check::check, format::format, lint::lint, worker::Worker};

use crate::{
    arguments::{Operation, is_stdin},
    finding::Finding,
    output::{Progress, Terminal},
};

pub(crate) struct Runner<'arguments> {
    worker: Worker<'arguments>,
    inputs: Vec<PathBuf>,
    checker: Option<Checker>,
}

impl<'arguments> Runner<'arguments> {
    pub(crate) fn new(operation: &'arguments Operation, stdin: Option<PathBuf>) -> Self {
        let inputs = operation.options().inputs.iter();

        Self {
            worker: Worker {
                operation,
                stdin,
                library: Library::default(),
            },

            inputs: inputs.filter(|input| !is_stdin(input)).cloned().collect(),
            checker: None,
        }
    }

    pub(crate) fn run(&mut self, project: &Project, terminal: &Terminal) -> Result<Report> {
        let files = self.select(project)?;

        files
            .par_iter()
            .try_for_each(|file| project.settings(file).map(drop))?;

        let mistakes: Vec<_> = project
            .problems()
            .into_iter()
            .filter(|problem| problem.origin == Origin::Settings)
            .map(|problem| Finding::problem(project, problem))
            .collect();

        if !mistakes.is_empty() {
            return Ok(Report::new(Vec::new(), mistakes, Vec::new()));
        }

        let action = match self.worker.operation {
            Operation::Check(_) => "Checking",
            Operation::Format(_) => "Formatting",
            Operation::Lint(_) => "Linting",
        };

        for file in &files {
            terminal.file(action, project.root(), file);
        }

        let worker = &self.worker;

        let (mut findings, changes) = match worker.operation {
            Operation::Check(_) => {
                let checker = self.checker.get_or_insert_with(|| Checker::new(false));
                let monitor = Monitor::default();

                let _progress = {
                    let monitor = monitor.clone();

                    Progress::new(terminal, action, "modules", move || monitor.progress())
                };

                let findings = check(checker, project, &worker.library, &files, &monitor)?;

                (findings, Vec::new())
            }

            Operation::Format(_) => {
                worker.process(terminal, action, &files, |path| format(project, path))
            }

            Operation::Lint(options) => worker.process(terminal, action, &files, |path| {
                lint(project, &worker.library, path, options)
            }),
        };

        let is_checking = matches!(worker.operation, Operation::Check(_));

        let problems = project
            .problems()
            .into_iter()
            .filter(|problem| is_checking || problem.origin != Origin::Instances);

        findings.extend(problems.map(|problem| Finding::problem(project, problem)));

        Ok(Report::new(files, findings, changes))
    }

    fn select(&self, project: &Project) -> Result<Vec<PathBuf>> {
        let purpose = match self.worker.operation {
            Operation::Check(_) => Purpose::Check,
            Operation::Format(_) => Purpose::Format,
            Operation::Lint(_) => Purpose::Lint,
        };

        let mut files = if self.worker.stdin.is_some() && self.inputs.is_empty() {
            Vec::new()
        } else {
            project.select(&self.inputs, purpose)?
        };

        if let Some(path) = &self.worker.stdin
            && !files.contains(path)
        {
            files.push(path.clone());
        }

        Ok(files)
    }
}
