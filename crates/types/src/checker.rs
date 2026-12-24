use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    mem,
    path::{Path, PathBuf},
    sync::Arc,
};

use instar_project::{Module, Project};
use rayon::{ThreadPool, ThreadPoolBuilder};

use super::{
    Error, Monitor,
    environment::{Assets, Library},
    finding::{Finding, Outcome, findings},
    flags::{Flags, hold},
    graph::{Files, Graph},
    groups::groups,
    session::Session,
    view::View,
};

const STACK_SIZE: usize = 8 << 20;

/// Checks a project, and later only what changed in it.
pub struct Checker {
    flags: Option<Arc<Flags>>,
    files: Files,
    kept: Vec<PathBuf>,
    session: Option<Session>,

    names: HashMap<Module, String>,

    libraries: HashMap<String, Library>,

    pool: ThreadPool,
    retains_types: bool,
}

impl Checker {
    /// Starts the threads that check modules.
    ///
    /// Answering questions about code needs the types of every expression, which take more memory.
    ///
    /// # Panics
    /// Panics if the operating system refuses to start threads.
    #[must_use]
    pub fn new(retains_types: bool) -> Self {
        Self {
            flags: None,
            files: Files::new(),
            kept: Vec::new(),
            session: None,
            names: HashMap::new(),
            libraries: HashMap::new(),
            pool: ThreadPoolBuilder::new()
                .stack_size(STACK_SIZE)
                .build()
                .expect("could not start threads"),

            retains_types,
        }
    }

    /// Keeps the types of files that later checks leave out, as long as nothing changes them.
    ///
    /// This replaces the files that were kept before.
    pub fn keep(&mut self, paths: Vec<PathBuf>) {
        self.kept = paths;
    }

    /// Checks files and everything that they import, and returns mistakes in the files.
    ///
    /// # Errors
    /// Settings disagree, or the environment of the code is unavailable.
    pub fn check(
        &mut self,
        project: &Project,
        assets: &dyn Assets,
        paths: &[PathBuf],
        monitor: &Monitor,
    ) -> Result<Outcome, Error> {
        if paths.is_empty() {
            return Ok(Outcome::default());
        }

        self.set_flags(project, paths)?;

        let mut graph = self
            .pool
            .install(|| Graph::new(project, assets, paths, &self.kept, &self.files, monitor))?;

        self.files = mem::take(&mut graph.files);

        if monitor.is_cancelled() {
            return Ok(Outcome {
                is_cancelled: true,
                ..Outcome::default()
            });
        }

        let mut flags = graph
            .units
            .iter()
            .flatten()
            .map(|unit| &unit.settings.flags);

        if !flags.all(|flags| self.flags.as_deref() == Some(flags)) {
            return Err(Error::Flags);
        }

        let result = self.run(project, assets, &graph, monitor);

        if result.is_err() {
            self.session = None;
        }

        let findings = result?;

        Ok(Outcome {
            is_cancelled: findings.is_none(),
            findings: findings.unwrap_or_default(),
            failures: graph.failures,
        })
    }

    /// Keeps the types of the last check for questions about code, if any check finished.
    ///
    /// Later checks can run while the view answers. Flags cannot change as long as it exists.
    ///
    /// # Errors
    /// Luau failed.
    pub fn view(&self) -> Result<Option<View>, Error> {
        let (Some(session), Some(flags)) = (&self.session, &self.flags) else {
            return Ok(None);
        };

        Ok(Some(View::new(
            session.view()?,
            self.names.clone(),
            self.libraries.clone(),
            self.files.clone(),
            Arc::clone(flags),
        )))
    }

    fn run(
        &mut self,
        project: &Project,
        assets: &dyn Assets,
        graph: &Graph,
        monitor: &Monitor,
    ) -> Result<Option<Vec<Finding>>, Error> {
        let groups = groups(project, assets, graph)?;

        let session = match self.session.take() {
            Some(session) if !session.is_crowded() => session,
            _ => Session::new(self.retains_types)?,
        };

        let session = self.session.insert(session);
        let modules = session.update(project, assets, graph, &self.files, &groups)?;

        let chains = graph.chains(&self.files);

        let mut roots: Vec<_> = graph
            .roots
            .iter()
            .filter_map(|root| Some((Reverse(chains[*root]), modules.get(root)?.clone())))
            .collect();

        roots.sort_unstable();
        roots.dedup_by(|left, right| left.1 == right.1);

        let roots: Vec<_> = roots.into_iter().map(|(_, name)| name).collect();

        session.check(&self.pool, &roots, monitor)?;

        if monitor.is_cancelled() {
            return Ok(None);
        }

        if self.retains_types {
            self.libraries = session.libraries(assets)?;

            self.names = modules
                .into_iter()
                .filter(|(_, name)| !session.is_outdated(name))
                .filter_map(|(position, name)| Some((graph.unit(position)?.module.clone(), name)))
                .collect();
        }

        let mut found = session.problems();

        found.extend(findings(session.reports(&roots)?, |path: &Path| {
            Some(Arc::clone(&self.files.get(path)?.text))
        }));

        found.sort_unstable();
        found.dedup();

        Ok(Some(found))
    }

    fn set_flags(&mut self, project: &Project, paths: &[PathBuf]) -> Result<(), Error> {
        let mut folders = HashSet::new();
        let mut found = None;

        for path in paths {
            if !folders.insert(path.parent()) {
                continue;
            }

            let settings = project.settings(path)?;

            if *found.get_or_insert_with(|| settings.flags.clone()) != settings.flags {
                return Err(Error::Flags);
            }
        }

        let flags = found.unwrap_or_default();

        if self.flags.as_deref() != Some(&flags) {
            self.session = None;
            self.files = HashMap::new();
            self.flags = None;
            self.flags = Some(hold(&flags)?);
        }

        Ok(())
    }
}
