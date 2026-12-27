use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
};

use crossbeam_channel::{Sender, unbounded};
use gen_lsp_types::ProgressToken;
use instar_assets::Library;
use instar_project::{Launch, Project};
use instar_types::{Monitor, View, evaluate};
use instar_watcher::Watcher;
use lsp_server::Request;

use super::{
    Client, Document, Error, Event, Result, Snapshot,
    checks::{self, Job},
    progress::Progress,
    settings::Settings,
};

pub(crate) struct Waiting {
    pub(crate) request: Request,
    pub(crate) paths: BTreeSet<PathBuf>,
}

pub(crate) enum Delay {
    Check,
    Wait,
    Retry(Waiting),
    Refuse(Request),
}

pub(crate) struct Folder {
    pub(crate) project: Project,
    pub(crate) view: Option<View>,

    pub(crate) settings: Option<Arc<Settings>>,

    pub(crate) documents: Arc<HashMap<PathBuf, Document>>,

    pub(crate) is_whole: bool,

    pub(crate) waiting: Vec<Waiting>,
    extra: BTreeSet<PathBuf>,
    finished: u64,

    watcher: Option<Watcher>,
    jobs: Sender<Job>,
    revision: u64,
    monitor: Monitor,
    progress: Progress,
}

impl Folder {
    pub(crate) fn open(
        root: &Path,
        is_whole: bool,
        client: &Arc<Client>,
        events: &Sender<Event>,
    ) -> Result<Self> {
        let project = Project::open(
            root,
            Launch {
                files: Vec::new(),
                overrides: Vec::new(),
                evaluate,
                is_shallow: !is_whole,
            },
        )?;

        let root = project.root().to_owned();
        let (jobs, receiver) = unbounded();

        checks::start(root.clone(), Arc::clone(client), receiver, events.clone());

        let watcher = {
            let events = events.clone();
            let name = root.clone();

            Watcher::new(&root, is_whole, move |change| {
                drop(events.send(Event::Changed {
                    root: name.clone(),
                    change,
                }));
            })
        };

        Ok(Self {
            project,
            view: None,
            settings: None,
            documents: Arc::default(),
            is_whole,
            waiting: Vec::new(),
            extra: BTreeSet::new(),
            finished: 0,
            watcher: watcher
                .map_err(|error| tracing::warn!("{}", Error::failed(&error)))
                .ok(),
            jobs,
            revision: 0,
            monitor: Monitor::default(),
            progress: Progress::new(Arc::clone(client)),
        })
    }

    pub(crate) fn is_unknown(&self, path: &Path) -> bool {
        self.is_running()
            && self
                .view
                .as_ref()
                .is_none_or(|view| view.text(path).is_none())
    }

    pub(crate) fn snapshot(
        &self,
        client: &Arc<Client>,
        library: &Library,
        settings: &Arc<Settings>,
        monitor: &Monitor,
    ) -> Snapshot {
        Snapshot {
            project: self.project.clone(),
            view: self.view.clone(),
            library: library.clone(),
            settings: Arc::clone(self.settings.as_ref().unwrap_or(settings)),
            client: Arc::clone(client),
            documents: Arc::clone(&self.documents),
            monitor: monitor.clone(),
            is_current: !self.is_running(),
            revision: self.finished,
        }
    }

    pub(crate) fn check(&mut self, snapshot: Snapshot) {
        self.monitor.cancel();
        self.monitor = snapshot.monitor.clone();
        self.progress.start();
        self.revision += 1;

        self.extra = self
            .waiting
            .iter()
            .flat_map(|waiting| waiting.paths.iter().cloned())
            .collect();

        drop(self.jobs.send(Job {
            snapshot,
            revision: self.revision,
            is_whole: self.is_whole,
            extra: self.extra.clone(),
        }));
    }

    pub(crate) fn finish(&mut self, revision: u64, view: Option<View>) -> bool {
        if view.is_some() {
            self.view = view;
        }

        let is_last = revision == self.revision;

        if is_last {
            self.progress.stop();
            self.finished = revision;
        }

        is_last
    }

    pub(crate) fn update(&mut self) -> bool {
        if !self.is_running() {
            return false;
        }

        self.progress.update(&self.monitor);

        self.progress.request()
    }

    pub(crate) fn is_running(&self) -> bool {
        self.revision != self.finished
    }

    pub(crate) fn show(&mut self, token: ProgressToken) {
        let name = self.project.root().file_name().unwrap_or_default();

        self.progress.show(token, &name.to_string_lossy());
    }

    pub(crate) fn stop(&self, token: &ProgressToken) {
        if self.progress.has(token) {
            self.monitor.cancel();
        }
    }

    pub(crate) fn postpone(&mut self, waiting: Waiting, revision: u64) -> Delay {
        let is_included = waiting.paths.is_subset(&self.extra);

        if !self.is_running() {
            if revision != self.finished {
                return Delay::Retry(waiting);
            }

            if is_included {
                return Delay::Refuse(waiting.request);
            }
        }

        self.waiting.push(waiting);

        if is_included {
            Delay::Wait
        } else {
            Delay::Check
        }
    }

    pub(crate) fn follow(&mut self) -> Vec<PathBuf> {
        let Some(watcher) = &mut self.watcher else {
            return Vec::new();
        };

        match watcher.follow(&self.project) {
            Ok(paths) => paths.into_iter().collect(),

            Err(error) => {
                tracing::warn!("{}", Error::failed(&error));

                Vec::new()
            }
        }
    }

    pub(crate) fn change(&mut self, paths: &[PathBuf]) -> Result<bool> {
        let project = self.project.change(paths)?;

        if project.is_same(&self.project) {
            return Ok(false);
        }

        self.project = project;

        Ok(true)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        self.monitor.cancel();
    }
}
