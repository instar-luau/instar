use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    mem,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use crossbeam_channel::{Receiver, Sender, at, never, select, unbounded};

use gen_lsp_types::{
    ApplyWorkspaceEditParams, ApplyWorkspaceEditRequest, ProgressToken, Request as Kind, Uri,
    WorkDoneProgressCreateParams, WorkDoneProgressCreateRequest, WorkspaceEdit, WorkspaceFolder,
};

use instar_assets::Library;
use instar_project::is_source;
use instar_syntax::File;
use instar_watcher::Change;
use lsp_server::{ErrorCode, Message, Request, RequestId, Response};
use rayon::{ThreadPool, ThreadPoolBuilder};
use serde_json::Value;

use super::{
    Client, Document, Error, Event, Result, STACK_SIZE, actions,
    checks::reason,
    document,
    folder::{Delay, Folder, Waiting},
    messages, opening,
    publisher::Publisher,
    routes,
    settings::Settings,
    symbols,
};

const DELAY: Duration = Duration::from_millis(50);
const INTERVAL: Duration = Duration::from_millis(100);

type Callback = Box<dyn FnOnce(&mut Server, Result<Value>)>;

pub(crate) struct Server {
    pub(crate) client: Arc<Client>,
    pub(crate) folders: BTreeMap<PathBuf, Folder>,

    pub(crate) settings: Arc<Settings>,

    publisher: Publisher,
    library: Library,
    pool: ThreadPool,
    events: Sender<Event>,
    receiver: Receiver<Event>,

    pending: HashMap<RequestId, Arc<AtomicBool>>,

    callbacks: HashMap<RequestId, Callback>,

    requests: i32,

    changes: BTreeMap<PathBuf, HashSet<PathBuf>>,

    deadline: Option<Instant>,
    pulse: Option<Instant>,

    is_stopping: bool,
}

impl Server {
    pub(crate) fn new(client: Arc<Client>, library: Library, parameters: &Value) -> Self {
        let (events, receiver) = unbounded();

        let mut server = Self {
            client,
            folders: BTreeMap::new(),
            settings: Arc::default(),
            publisher: Publisher::default(),
            library,
            pool: ThreadPoolBuilder::new()
                .stack_size(STACK_SIZE)
                .build()
                .expect("could not start threads"),
            events,
            receiver,
            pending: HashMap::new(),
            callbacks: HashMap::new(),
            requests: 0,
            changes: BTreeMap::new(),
            deadline: None,
            pulse: None,
            is_stopping: false,
        };

        server.configure(parameters["initializationOptions"].clone());

        for uri in roots(parameters) {
            server.add(&uri);
        }

        server.request_settings();

        server
    }

    pub(crate) fn run(&mut self, messages: &Receiver<Message>) -> bool {
        loop {
            let timer = [self.deadline, self.pulse]
                .into_iter()
                .flatten()
                .min()
                .map_or_else(never, at);

            let receiver = self.receiver.clone();

            select! {
                recv(messages) -> message => match message {
                    Ok(Message::Request(request)) => self.request(request),
                    Ok(Message::Response(response)) => self.response(response),
                    Ok(Message::Notification(notification)) if notification.method == "exit" => {
                        return self.is_stopping;
                    }
                    Ok(Message::Notification(notification)) => {
                        if let Err(error) = messages::receive(self, notification) {
                            self.client.fail(&error);
                        }
                    }
                    Err(_) => return false,
                },
                recv(receiver) -> event => {
                    if let Ok(event) = event {
                        self.event(event);
                    }
                }
                recv(timer) -> time => {
                    let is_due = |timer: Option<Instant>| {
                        timer.is_some_and(|timer| time.is_ok_and(|time| timer <= time))
                    };

                    if is_due(self.deadline) {
                        self.reload();
                    }

                    if is_due(self.pulse) {
                        self.update();
                    }
                }
            }
        }
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Answered(response) => self.answer(response),
            Event::Edited { id, edit } => self.apply(id, edit),

            Event::Outdated { root } => {
                if let Some(folder) = self.folders.get_mut(&root) {
                    folder.view = None;
                }

                self.check(&root);
            }

            Event::Postponed {
                root,
                waiting,
                revision,
            } => {
                let Some(folder) = self.folders.get_mut(&root) else {
                    self.ask(waiting);

                    return;
                };

                match folder.postpone(waiting, revision) {
                    Delay::Check => self.check(&root),
                    Delay::Wait => {}
                    Delay::Retry(waiting) => self.ask(waiting),

                    Delay::Refuse(request) => {
                        self.answer(refusal(request.id, &Error::Unchecked(BTreeSet::new())));
                    }
                }
            }

            Event::Reported { root, report } => {
                let folders = &self.folders;

                self.publisher.publish(&self.client, report, |path| {
                    home(folders, path).is_some_and(|home| *home == root)
                });
            }

            Event::Changed { root, change } => {
                let Some(folder) = self.folders.get(&root) else {
                    return;
                };

                let paths = match change {
                    Change::Paths(paths) => paths,

                    Change::Lost => {
                        let mut paths = folder.project.outside();
                        paths.push(root.clone());

                        paths
                    }
                };

                self.changed(&root, paths);
            }

            Event::Checked {
                root,
                revision,
                view,
            } => {
                let Some(folder) = self.folders.get_mut(&root) else {
                    return;
                };

                if !folder.finish(revision, view) {
                    return;
                }

                let waiting = mem::take(&mut folder.waiting);
                let unread = folder.follow();

                if !unread.is_empty() {
                    self.changed(&root, unread);
                }

                self.resume(waiting);
            }
        }
    }

    pub(crate) fn changed(&mut self, root: &Path, paths: impl IntoIterator<Item = PathBuf>) {
        self.changes
            .entry(root.to_owned())
            .or_default()
            .extend(paths);

        self.deadline.get_or_insert_with(|| Instant::now() + DELAY);
    }

    fn reload(&mut self) {
        self.deadline = None;

        for (root, paths) in mem::take(&mut self.changes) {
            let paths: Vec<_> = paths.into_iter().collect();

            let Some(folder) = self.folders.get_mut(&root) else {
                continue;
            };

            match folder.change(&paths) {
                Ok(true) => self.check(&root),
                Ok(false) => {}
                Err(error) => self.client.fail(&error),
            }
        }
    }

    pub(crate) fn check(&mut self, root: &Path) {
        if let Some(folder) = self.folders.get_mut(root) {
            let snapshot =
                folder.snapshot(&self.client, &self.library, &self.settings, &Arc::default());

            folder.check(snapshot);

            if self.client.supports("/window/workDoneProgress") {
                self.pulse.get_or_insert_with(|| Instant::now() + INTERVAL);
            }
        }
    }

    fn update(&mut self) {
        let is_running = self.folders.values().any(Folder::is_running);

        self.pulse = is_running.then(|| Instant::now() + INTERVAL);

        let roots: Vec<_> = self
            .folders
            .iter_mut()
            .filter_map(|(root, folder)| folder.update().then(|| root.clone()))
            .collect();

        for root in roots {
            let token = ProgressToken::String(format!("instar/{}", self.requests));

            let parameters = WorkDoneProgressCreateParams {
                token: token.clone(),
            };

            self.query::<WorkDoneProgressCreateRequest>(parameters, move |server, result| {
                if result.is_ok()
                    && let Some(folder) = server.folders.get_mut(&root)
                {
                    folder.show(token);
                }
            });
        }
    }

    fn request(&mut self, request: Request) {
        if request.method == "shutdown" {
            self.is_stopping = true;
            self.folders.clear();
            self.client.send(Response::new_ok(request.id, Value::Null));

            return;
        }

        if self.is_stopping {
            self.client.send(Response::new_err(
                request.id,
                ErrorCode::InvalidRequest as i32,
                "The server is shutting down.".to_owned(),
            ));

            return;
        }

        self.pending.insert(request.id.clone(), Arc::default());

        self.ask(Waiting {
            request,
            paths: BTreeSet::new(),
        });
    }

    fn ask(
        &mut self,
        Waiting {
            request,
            paths: known,
        }: Waiting,
    ) {
        let Some(is_cancelled) = self.pending.get(&request.id) else {
            return;
        };

        let Some(route) = routes::find(&request.method) else {
            self.answer(Response::new_err(
                request.id,
                ErrorCode::MethodNotFound as i32,
                format!("`{}` is not supported.", request.method),
            ));

            return;
        };

        if request.method == "workspace/symbol" {
            self.search(request);

            return;
        }

        if request.method == "workspace/executeCommand"
            && request.params["command"] == actions::OPEN_CONFIGURATION_COMMAND
        {
            opening::open(self, request.id);

            return;
        }

        let owner = address(&request.params).and_then(|uri| document::path(&uri).ok());

        let Some((path, root)) = owner.and_then(|path| self.owner(&path)) else {
            self.answer(if request.method == "workspace/executeCommand" {
                let error = Error::Invalid(
                    "This command needs the address of a file in an open folder.".to_owned(),
                );

                refusal(request.id, &error)
            } else {
                Response::new_ok(request.id, Value::Null)
            });

            return;
        };

        let is_cancelled = Arc::clone(is_cancelled);

        let Some(folder) = self.folders.get_mut(&root) else {
            return;
        };

        if route.needs_types && folder.is_unknown(&path) {
            folder.waiting.push(Waiting {
                request,
                paths: known,
            });

            return;
        }

        let snapshot = folder.snapshot(&self.client, &self.library, &self.settings, &is_cancelled);

        let events = self.events.clone();

        self.pool.spawn(move || {
            let result = snapshot.proceed().and_then(|()| {
                catch_unwind(AssertUnwindSafe(|| {
                    (route.answer)(&snapshot, &request.params)
                }))
                .unwrap_or_else(|panic| Err(Error::Failed(reason(&*panic))))
            });

            let event = match result {
                Ok(value) if request.method == "workspace/executeCommand" && !value.is_null() => {
                    match serde_json::from_value(value) {
                        Ok(edit) => Event::Edited {
                            id: request.id,
                            edit,
                        },

                        Err(error) => Event::Answered(refusal(request.id, &error.into())),
                    }
                }

                Ok(value) => Event::Answered(Response::new_ok(request.id, value)),

                Err(Error::Unchecked(mut paths)) => {
                    paths.extend(known);

                    Event::Postponed {
                        root,
                        waiting: Waiting { request, paths },
                        revision: snapshot.revision,
                    }
                }

                Err(error) => Event::Answered(refusal(request.id, &error)),
            };

            drop(events.send(event));
        });
    }

    fn resume(&mut self, waiting: Vec<Waiting>) {
        for waiting in waiting {
            self.ask(waiting);
        }
    }

    fn search(&self, request: Request) {
        let Some(is_cancelled) = self.pending.get(&request.id) else {
            return;
        };

        let snapshots: Vec<_> = self
            .folders
            .values()
            .filter(|folder| folder.is_whole)
            .map(|folder| {
                folder.snapshot(&self.client, &self.library, &self.settings, is_cancelled)
            })
            .collect();

        let events = self.events.clone();

        self.pool.spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                symbols::workspace(&snapshots, &request.params)
            }))
            .unwrap_or_else(|panic| Err(Error::Failed(reason(&*panic))));

            let response = match result {
                Ok(value) => Response::new_ok(request.id, value),
                Err(error) => refusal(request.id, &error),
            };

            drop(events.send(Event::Answered(response)));
        });
    }

    fn apply(&mut self, id: RequestId, edit: WorkspaceEdit) {
        let parameters = ApplyWorkspaceEditParams {
            label: None,
            edit,
            metadata: None,
        };

        self.query::<ApplyWorkspaceEditRequest>(parameters, move |server, result| {
            let result = result.and_then(|result| {
                if result.applied {
                    return Ok(());
                }

                Err(Error::Refused(result.failure_reason.unwrap_or_else(|| {
                    "The editor did not make the change.".to_owned()
                })))
            });

            server.answer(match result {
                Ok(()) => Response::new_ok(id, true),
                Err(error) => refusal(id, &error),
            });
        });
    }

    pub(crate) fn answer(&mut self, response: Response) {
        if self.pending.remove(&response.id).is_some() {
            self.client.send(response);
        }
    }

    pub(crate) fn cancel(&mut self, id: &RequestId) {
        if let Some(is_cancelled) = self.pending.get(id) {
            is_cancelled.store(true, Ordering::Relaxed);
            self.answer(refusal(id.clone(), &Error::Cancelled));
        }
    }

    pub(crate) fn query<Question: Kind>(
        &mut self,
        parameters: Question::Params,
        then: impl FnOnce(&mut Self, Result<Question::Result>) + 'static,
    ) {
        self.requests += 1;

        let id = RequestId::from(self.requests);
        let method = Question::METHOD.to_string();

        self.client
            .send(Request::new(id.clone(), method, parameters));

        self.callbacks.insert(
            id,
            Box::new(move |server, value| {
                let value = value.and_then(|value| Ok(serde_json::from_value(value)?));

                then(server, value);
            }),
        );
    }

    fn response(&mut self, response: Response) {
        let Some(callback) = self.callbacks.remove(&response.id) else {
            return;
        };

        let result = match response.error {
            Some(error) => Err(Error::Refused(error.message)),
            None => Ok(response.result.unwrap_or_default()),
        };

        callback(self, result);
    }

    pub(crate) fn owner(&self, path: &Path) -> Option<(PathBuf, PathBuf)> {
        let path = self
            .folders
            .values()
            .next()
            .and_then(|folder| folder.project.identify(path).ok())
            .unwrap_or_else(|| path.to_owned());

        let root = home(&self.folders, &path)?.clone();

        Some((path, root))
    }

    pub(crate) fn add(&mut self, uri: &Uri) {
        let result = document::path(uri)
            .and_then(|path| Folder::open(&path, true, &self.client, &self.events));

        match result {
            Ok(folder) => {
                let root = folder.project.root().to_owned();

                if self.folders.get(&root).is_some_and(|known| known.is_whole) {
                    return;
                }

                let documents = self.release(|path| path.starts_with(&root));

                self.folders.insert(root.clone(), folder);
                self.adopt(documents);
                self.check(&root);
            }

            Err(error) => self.client.fail(&error),
        }
    }

    pub(crate) fn remove(&mut self, uri: &Uri) {
        let Ok(path) = document::path(uri) else {
            return;
        };

        let Some(root) = self
            .folders
            .iter()
            .find(|(root, folder)| {
                **root == path
                    || folder
                        .project
                        .identify(&path)
                        .is_ok_and(|path| path == **root)
            })
            .map(|(root, _)| root.clone())
        else {
            return;
        };

        let Some(mut folder) = self.folders.remove(&root) else {
            return;
        };

        let waiting = mem::take(&mut folder.waiting);

        let documents = contents(&folder, |_| true);

        self.adopt(documents);
        self.hide();
        self.resume(waiting);
    }

    fn hide(&mut self) {
        let folders = &self.folders;

        self.publisher
            .retain(&self.client, |path| home(folders, path).is_some());
    }

    fn release(&mut self, is_moved: impl Fn(&Path) -> bool) -> Vec<(PathBuf, Document, File)> {
        let mut released = Vec::new();

        for folder in self.folders.values_mut() {
            for (path, document, file) in contents(folder, &is_moved) {
                match folder.project.edit(&path, None) {
                    Ok(project) => folder.project = project,
                    Err(error) => self.client.fail(&error.into()),
                }

                Arc::make_mut(&mut folder.documents).remove(&path);
                released.push((path, document, file));
            }
        }

        self.prune();

        released
    }

    fn adopt(&mut self, documents: Vec<(PathBuf, Document, File)>) {
        for (path, document, file) in documents {
            if let Err(error) = self.open(&path, document, file) {
                self.client.fail(&error);
            }
        }
    }

    fn prune(&mut self) {
        let mut waiting = Vec::new();

        self.folders.retain(|_, folder| {
            let is_kept = folder.is_whole || !folder.documents.is_empty();

            if !is_kept {
                waiting.append(&mut folder.waiting);
            }

            is_kept
        });

        self.hide();
        self.resume(waiting);
    }

    pub(crate) fn open(&mut self, path: &Path, document: Document, file: File) -> Result<()> {
        if !is_source(path) {
            return Ok(());
        }

        let (path, root) = if let Some(owner) = self.owner(path) {
            owner
        } else {
            let directory = path.parent().unwrap_or(path);
            let folder = Folder::open(directory, false, &self.client, &self.events)?;
            let path = folder.project.identify(path)?;
            let root = folder.project.root().to_owned();

            self.folders.insert(root.clone(), folder);

            (path, root)
        };

        if let Some(folder) = self.folders.get_mut(&root) {
            folder.project = folder.project.edit(&path, Some(file))?;
            Arc::make_mut(&mut folder.documents).insert(path, document);
        }

        self.check(&root);

        Ok(())
    }

    pub(crate) fn edit(
        &mut self,
        uri: &Uri,
        version: i32,
        change: impl FnOnce(&File) -> File,
    ) -> Result<()> {
        let Some((path, root)) = self.owner(&document::path(uri)?) else {
            return Ok(());
        };

        let Some(folder) = self.folders.get_mut(&root) else {
            return Ok(());
        };

        let Some(document) = Arc::make_mut(&mut folder.documents).get_mut(&path) else {
            return Ok(());
        };

        document.version = version;

        let file = change(&folder.project.file(&path)?);

        folder.project = folder.project.edit(&path, Some(file))?;
        self.check(&root);

        Ok(())
    }

    pub(crate) fn close(&mut self, uri: &Uri) -> Result<()> {
        let Some((path, root)) = self.owner(&document::path(uri)?) else {
            return Ok(());
        };

        let Some(folder) = self.folders.get_mut(&root) else {
            return Ok(());
        };

        if Arc::make_mut(&mut folder.documents).remove(&path).is_none() {
            return Ok(());
        }

        folder.project = folder.project.edit(&path, None)?;
        self.client.tokens.forget(&path);
        self.prune();
        self.check(&root);

        Ok(())
    }
}

fn home<'folders>(
    folders: &'folders BTreeMap<PathBuf, Folder>,
    path: &Path,
) -> Option<&'folders PathBuf> {
    folders
        .iter()
        .filter(|(root, folder)| {
            path.starts_with(root) && (folder.is_whole || path.parent() == Some(root.as_path()))
        })
        .max_by_key(|(root, _)| root.components().count())
        .map(|(root, _)| root)
}

fn contents(folder: &Folder, is_wanted: impl Fn(&Path) -> bool) -> Vec<(PathBuf, Document, File)> {
    folder
        .project
        .open_files()
        .filter(|(path, _)| is_wanted(path))
        .filter_map(|(path, file)| {
            let document = folder.documents.get(path)?.clone();

            Some((path.to_owned(), document, file.clone()))
        })
        .collect()
}

pub(crate) fn refusal(id: RequestId, error: &Error) -> Response {
    if matches!(error, Error::Failed(_)) {
        tracing::error!("{error}");
    }

    Response {
        id,
        result: None,
        error: Some(error.response()),
    }
}

fn address(parameters: &Value) -> Option<Uri> {
    [
        "/textDocument/uri",
        "/item/uri",
        "/data/uri",
        "/arguments/0",
        "/files/0/oldUri",
    ]
    .into_iter()
    .find_map(|pointer| parameters.pointer(pointer)?.as_str()?.parse().ok())
}

fn roots(parameters: &Value) -> Vec<Uri> {
    if let Ok(folders) =
        serde_json::from_value::<Vec<WorkspaceFolder>>(parameters["workspaceFolders"].clone())
    {
        return folders.into_iter().map(|folder| folder.uri).collect();
    }

    parameters["rootUri"]
        .as_str()
        .and_then(|uri| uri.parse().ok())
        .into_iter()
        .collect()
}
