use std::path::PathBuf;

use eyre::Result;
use instar_assets::Library;
use instar_project::{Origin, Project, Purpose};
use instar_types::{Checker, Monitor};
use rayon::iter::{IntoParallelRefIterator as _, ParallelIterator as _};

use super::{Report, check::check, worker::Worker};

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
            checker: matches!(operation, Operation::Check(_)).then(|| Checker::new(false)),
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

        let (mut findings, changes) = match self.checker.as_mut() {
            Some(checker) => {
                let monitor = Monitor::default();

                let _progress = {
                    let monitor = monitor.clone();

                    Progress::new(terminal, action, "modules", move || monitor.progress())
                };

                let findings = check(checker, project, &self.worker.library, &files, &monitor)?;

                (findings, Vec::new())
            }

            None => self.worker.process(project, terminal, action, &files),
        };

        let is_checking = self.checker.is_some();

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
