use std::{
    any::Any,
    collections::{BTreeSet, HashMap},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use crossbeam_channel::{Receiver, Sender};
use gen_lsp_types::Diagnostic;
use instar_assets::Names;
use instar_project::{Problem, Purpose, Settings};
use instar_types::{Checker, Monitor, View};
use line_index::LineIndex;
use rayon::iter::{IntoParallelRefIterator as _, ParallelIterator as _};

use super::{
    Client, Error, Event, Result, STACK_SIZE, Snapshot,
    diagnostics::{Checked, Reporter, lint},
    imports,
    publisher::{Diagnostics, Report},
    settings::Diagnostics as Scope,
};

pub(crate) struct Job {
    pub(crate) snapshot: Snapshot,
    pub(crate) revision: u64,
    pub(crate) monitor: Monitor,

    pub(crate) is_whole: bool,
    pub(crate) extra: BTreeSet<PathBuf>,
}

impl Job {
    fn paths(&self) -> Result<(BTreeSet<PathBuf>, BTreeSet<PathBuf>)> {
        let Snapshot {
            project,
            settings,
            documents,
            ..
        } = &self.snapshot;

        let mut checked = BTreeSet::new();
        let mut linted = BTreeSet::new();

        if self.is_whole && settings.diagnostics == Scope::Project {
            checked.extend(project.select(&[], Purpose::Check)?);
            linted.extend(project.select(&[], Purpose::Lint)?);
        }

        for path in documents.keys() {
            checked.insert(path.clone());

            if project.is_selected(path, Purpose::Lint)? {
                linted.insert(path.clone());
            }
        }

        Ok((checked, linted))
    }
}

pub(crate) fn start(
    root: PathBuf,
    client: Arc<Client>,
    jobs: Receiver<Job>,
    events: Sender<Event>,
) {
    let checks = Checks {
        root,
        client,
        events,
        checker: Checker::new(true),
        linted: HashMap::new(),
        found: HashMap::new(),
        failure: None,
        has_retried: false,
    };

    thread::Builder::new()
        .name("checks".to_owned())
        .stack_size(STACK_SIZE)
        .spawn(move || checks.run(&jobs))
        .expect("could not start a thread");
}

struct Linted {
    text: Arc<str>,
    settings: Arc<Settings>,
    names: Arc<Names>,
    diagnostics: Vec<Diagnostic>,
}

struct Checks {
    root: PathBuf,
    client: Arc<Client>,
    events: Sender<Event>,
    checker: Checker,
    linted: HashMap<PathBuf, Linted>,
    found: HashMap<PathBuf, Checked>,

    failure: Option<String>,
    has_retried: bool,
}

impl Checks {
    fn run(mut self, jobs: &Receiver<Job>) {
        while let Ok(mut job) = jobs.recv() {
            while let Ok(newer) = jobs.try_recv() {
                job = newer;
            }

            let result =
                catch_unwind(AssertUnwindSafe(|| self.check(&job))).unwrap_or_else(|panic| {
                    self.checker = Checker::new(true);

                    Err(Error::Failed(reason(&*panic)))
                });

            if result.is_err() {
                self.checker.keep(Vec::new());
            }

            if matches!(result, Err(Error::Flags(_))) && !self.has_retried {
                self.has_retried = true;

                drop(self.events.send(Event::Outdated {
                    root: self.root.clone(),
                }));

                continue;
            }

            self.has_retried = false;

            let view = match result {
                Ok(view) => {
                    if view.is_some() {
                        self.failure = None;
                    }

                    view
                }

                Err(error) => {
                    self.fail(&error);

                    None
                }
            };

            drop(self.events.send(Event::Checked {
                root: self.root.clone(),
                revision: job.revision,
                view,
            }));

            if let Err(error) = imports::prepare(&job.snapshot) {
                self.fail(&error);
            }
        }
    }

    fn fail(&mut self, error: &Error) {
        let message = error.to_string();

        if self.failure.as_ref() != Some(&message) {
            self.client.fail(error);
            self.failure = Some(message);
        }
    }

    fn check(&mut self, job: &Job) -> Result<Option<View>> {
        let snapshot = &job.snapshot;
        let project = &snapshot.project;
        let (checked, linted) = job.paths()?;
        let mut problems = self.lint(snapshot, &linted);

        self.found.retain(|path, _| checked.contains(path));

        if job.monitor.is_cancelled() {
            return Ok(None);
        }

        self.report(snapshot, &problems, false)?;

        if !job.extra.is_empty() {
            self.checker.keep(job.extra.iter().cloned().collect());
        }

        let paths: Vec<_> = checked.union(&job.extra).cloned().collect();

        let outcome = self
            .checker
            .check(project, &snapshot.library, &paths, &job.monitor)?;

        if outcome.is_cancelled {
            return Ok(None);
        }

        for error in &outcome.failures {
            tracing::warn!("{}", Error::failed(error));
        }

        self.found.clear();

        for finding in outcome.findings {
            if job.extra.contains(&finding.path) && !checked.contains(&finding.path)
                || !project.is_selected(&finding.path, Purpose::Check)?
            {
                continue;
            }

            if !self.found.contains_key(&finding.path) {
                let checked = Checked {
                    text: project.text(&finding.path)?,
                    findings: Vec::new(),
                };

                self.found.insert(finding.path.clone(), checked);
            }

            if let Some(checked) = self.found.get_mut(&finding.path) {
                checked.findings.push(finding);
            }
        }

        let view = self.checker.view()?;

        problems.extend(project.problems());
        self.report(snapshot, &problems, true)?;

        Ok(view)
    }

    fn lint(&mut self, snapshot: &Snapshot, paths: &BTreeSet<PathBuf>) -> Vec<Problem> {
        self.linted.retain(|path, _| paths.contains(path));

        let paths: Vec<_> = paths.iter().collect();

        let known = &self.linted;

        let results: Vec<_> = paths
            .par_iter()
            .map(|path| (*path, lint_again(snapshot, path, known.get(*path))))
            .collect();

        for (path, result) in results {
            match result {
                Ok(Some(linted)) => {
                    self.linted.insert(path.clone(), linted);
                }

                Ok(None) => {}

                Err(error) => {
                    self.linted.remove(path);
                    self.fail(&error);
                }
            }
        }

        self.linted
            .values()
            .flat_map(|linted| linted.names.problems.iter().cloned())
            .chain(snapshot.project.problems())
            .collect()
    }

    fn report(&self, snapshot: &Snapshot, problems: &[Problem], is_final: bool) -> Result<()> {
        let encoding = self.client.encoding;
        let mut diagnostics = Diagnostics::new();

        for (path, checked) in &self.found {
            let text = snapshot.project.text(path)?;

            let linted = self
                .linted
                .get(path)
                .map_or(&[][..], |linted| &linted.diagnostics);

            diagnostics.insert(path.clone(), checked.diagnostics(&text, encoding, linted));
        }

        for (path, linted) in &self.linted {
            if !linted.diagnostics.is_empty() {
                diagnostics
                    .entry(path.clone())
                    .or_default()
                    .extend(linted.diagnostics.iter().cloned());
            }
        }

        for problem in problems {
            let Some(path) = &problem.path else {
                continue;
            };

            let Ok(text) = snapshot.project.contents(path) else {
                continue;
            };

            let reporter = Reporter {
                text: &text,
                lines: &LineIndex::new(&text),
                encoding,
            };

            let diagnostic = reporter.problem(problem);
            let known = diagnostics.entry(path.clone()).or_default();

            if !known.contains(&diagnostic) {
                known.push(diagnostic);
            }
        }

        drop(self.events.send(Event::Reported {
            root: self.root.clone(),
            report: Report {
                diagnostics,
                documents: Arc::clone(&snapshot.documents),
                is_final,
            },
        }));

        Ok(())
    }
}

fn lint_again(snapshot: &Snapshot, path: &Path, known: Option<&Linted>) -> Result<Option<Linted>> {
    let project = &snapshot.project;
    let text = project.text(path)?;
    let settings = project.settings(path)?;
    let names = snapshot.library.names(project, path)?;

    if known.is_some_and(|known| {
        Arc::ptr_eq(&known.text, &text)
            && Arc::ptr_eq(&known.settings, &settings)
            && Arc::ptr_eq(&known.names, &names)
    }) {
        return Ok(None);
    }

    let file = project.file(path)?;

    Ok(Some(Linted {
        diagnostics: lint(&file, &settings, &names, snapshot.client.encoding),
        text,
        settings,
        names,
    }))
}

pub(crate) fn reason(panic: &(dyn Any + Send)) -> String {
    let reason = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("Unknown failure.");

    format!("Internal error: {reason}")
}
