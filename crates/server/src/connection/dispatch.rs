use std::{
    mem,
    ops::ControlFlow,
    sync::{Arc, Mutex, Weak, mpsc},
    thread::{self, JoinHandle},
};

use instar_bridge::Frontend;

use tokio::{
    sync::{OwnedSemaphorePermit, oneshot},
    task,
};

use tokio_util::sync::CancellationToken;

use tower_lsp_server::{
    gen_lsp_types::{Range as ProtocolRange, TextEdit, Uri},
    jsonrpc::{Error, Result},
};

use super::{
    message::{Action, Delivery, Mailbox, Message, Target},
    native,
    operation::{Consistency, Guard, Operation},
    source::{self, Ticket},
};

use crate::{
    editing,
    error::failure,
    project::{Project, Snapshot},
    workspace::State,
};

type Deferred<Output> = (
    Box<Snapshot>,
    Box<dyn FnOnce(&mut Project, &mut Frontend<'_>) -> Result<Output> + Send>,
);

pub(crate) struct Connection {
    sender: Mailbox,
    threads: Mutex<Vec<JoinHandle<()>>>,
    current: Arc<Mutex<Weak<Operation>>>,
}

impl Connection {
    pub(crate) fn revision(&self) -> u64 {
        self.sender.revision()
    }

    pub(crate) fn new() -> eyre::Result<Self> {
        let (sender, receiver) = Mailbox::new();
        let (worker, requests) = mpsc::channel();
        let current = Arc::new(Mutex::new(Weak::new()));
        let active = Arc::clone(&current);
        let completed = sender.clone();

        let native = thread::Builder::new()
            .name("native".to_owned())
            .spawn(move || native::run(&requests, &completed, &active, true))?;

        let (discovery, jobs) = mpsc::channel();
        let completed = sender.clone();

        let indexer = thread::Builder::new()
            .name("discovery".to_owned())
            .spawn(move || native::run(&jobs, &completed, &Mutex::default(), false))?;

        let source = match thread::Builder::new()
            .name("source".to_owned())
            .spawn(move || source::run(&receiver, &worker, &discovery))
        {
            Ok(source) => source,

            Err(error) => {
                drop(native.join());
                drop(indexer.join());

                return Err(error.into());
            }
        };

        Ok(Self {
            sender,
            threads: Mutex::new(vec![source, native, indexer]),
            current,
        })
    }

    async fn request<Output>(
        &self,
        operation: Arc<Operation>,
        message: impl FnOnce(Arc<Operation>, oneshot::Sender<Result<Output>>) -> Message,
    ) -> Result<Output> {
        let (sender, receiver) = oneshot::channel();
        let mut guard = Guard(Some(Arc::clone(&operation)));
        self.sender.send(message(operation, sender))?;

        let result = receiver.await.map_err(failure)?;
        guard.0 = None;

        result
    }

    pub(crate) async fn source<ValueType: Send + 'static>(
        &self,
        uri: Uri,
        operation: Arc<Operation>,
        execute: impl FnOnce(&mut Project) -> Result<ValueType> + Send + 'static,
    ) -> Result<ValueType> {
        self.dispatch(uri, operation, move |project| {
            execute(project).map(ControlFlow::Break)
        })
        .await
    }

    pub(crate) async fn dispatch<ValueType: Send + 'static>(
        &self,
        uri: Uri,
        operation: Arc<Operation>,
        execute: impl FnOnce(&mut Project) -> Result<ControlFlow<ValueType, Deferred<ValueType>>>
        + Send
        + 'static,
    ) -> Result<ValueType> {
        let mailbox = self.sender.clone();

        self.request(operation, move |pending, sender| Message::Source {
            uri,
            operation: Some(Arc::clone(&pending)),
            execute: Box::new(move |project, sequence| {
                let project = match project {
                    Ok(project) => project,

                    Err(error) => {
                        drop(sender.send(pending.check().and(Err(error))));

                        return;
                    }
                };

                let generation = project.generation;
                let invalidation = project.invalidation;

                let result = match pending.check().and_then(|()| execute(project)) {
                    Ok(ControlFlow::Break(output)) => Ok(output),
                    Err(error) => Err(error),

                    Ok(ControlFlow::Continue((snapshot, query))) => {
                        drop(mailbox.send(Message::Query {
                            target: Target::Snapshot(snapshot),
                            action: action(Arc::clone(&pending), sender, query),
                            operation: pending,
                        }));

                        return;
                    }
                };

                if mailbox.is_current(sequence) {
                    drop(sender.send(pending.check().and(result)));

                    return;
                }

                let root = project.workspace.directory().to_owned();

                drop(mailbox.send(Message::Control(Box::new(move |state| {
                    let is_valid = state.projects.get(&root).is_some_and(|project| {
                        project.invalidation == invalidation
                            && (pending.consistency == Consistency::Snapshot
                                || project.generation == generation)
                    });

                    drop(sender.send(if is_valid {
                        pending.check().and(result)
                    } else {
                        Err(Error::content_modified())
                    }));
                }))));
            }),
        })
        .await
    }

    pub(crate) async fn formatting(
        &self,
        uri: Uri,
        operation: Arc<Operation>,
        permit: OwnedSemaphorePermit,
        range: Option<ProtocolRange>,
    ) -> Result<Option<Vec<TextEdit>>> {
        let mut guard = Guard(Some(Arc::clone(&operation)));
        let pending = Arc::clone(&operation);

        let (document, encoding, settings, range, ticket, sequence) = self
            .control(move |state| {
                pending.check()?;

                let root = state.select(&uri)?;
                state.synchronize(&root)?;

                let project = state
                    .projects
                    .get_mut(&root)
                    .expect("Internal error: formatting project is missing.");

                project
                    .workspace
                    .set_cancellation(pending.cancellation.clone());

                let captured: Result<_> = (|| {
                    let module = project.module(&uri)?;
                    let document = project.snapshot(&module)?;
                    let encoding = project.encoding;

                    let range = range
                        .map(|range| document.bytes(range, encoding))
                        .transpose()?;

                    let settings = project.workspace.formatting(&module).map_err(failure)?;

                    Ok((document, encoding, settings, range))
                })();

                project.workspace.set_cancellation(CancellationToken::new());
                let (document, encoding, settings, range) = captured?;
                let ticket = Ticket::capture(state, root);

                Ok((
                    document,
                    encoding,
                    settings,
                    range,
                    ticket,
                    state.history.sequence,
                ))
            })
            .await?;

        let pending = Arc::clone(&operation);

        let result = task::spawn_blocking(move || {
            let result = pending
                .check()
                .and_then(|()| editing::format(&document, encoding, &settings, range));

            drop(permit);

            result
        })
        .await
        .map_err(failure)?;

        let result = self
            .control(move |state| {
                if !ticket.is_valid(state) || state.history.sequence != sequence {
                    Err(Error::content_modified())
                } else {
                    operation.check().and(result)
                }
            })
            .await;

        guard.0 = None;

        result
    }

    pub(crate) async fn query<ValueType: Send + 'static>(
        &self,
        target: Target,
        operation: Arc<Operation>,
        execute: impl FnOnce(&mut Project, &mut Frontend<'_>) -> Result<ValueType> + Send + 'static,
    ) -> Result<ValueType> {
        self.request(operation, move |pending, sender| Message::Query {
            target,
            action: action(Arc::clone(&pending), sender, execute),
            operation: pending,
        })
        .await
    }

    pub(crate) async fn update<ValueType: Send + 'static>(
        &self,
        uri: Uri,
        execute: impl FnOnce(&mut Project) -> Result<ValueType> + Send + 'static,
    ) -> Result<ValueType> {
        let (sender, receiver) = oneshot::channel();

        self.sender.send(Message::Source {
            uri,
            operation: None,
            execute: Box::new(move |project, _| {
                drop(sender.send(project.and_then(execute)));
            }),
        })?;

        receiver.await.map_err(failure)?
    }

    pub(crate) async fn control<ValueType: Send + 'static>(
        &self,
        execute: impl FnOnce(&mut State) -> Result<ValueType> + Send + 'static,
    ) -> Result<ValueType> {
        let (sender, receiver) = oneshot::channel();

        self.sender.send(Message::Control(Box::new(move |state| {
            drop(sender.send(execute(state)));
        })))?;

        receiver.await.map_err(failure)?
    }

    pub(crate) fn stop(&self) -> eyre::Result<()> {
        if let Some(operation) = self
            .current
            .lock()
            .expect("Internal error: active operation mutex is poisoned.")
            .upgrade()
        {
            operation.cancel();
        }

        drop(self.sender.send(Message::Stop));

        let threads = mem::take(
            &mut *self
                .threads
                .lock()
                .expect("Internal error: worker threads mutex is poisoned."),
        );

        let mut failure = None;

        for thread in threads {
            if let Err(payload) = thread.join() {
                let message = payload
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                    .unwrap_or("Unknown panic payload.");

                failure = Some(eyre::eyre!("Worker thread panicked. {message}"));
            }
        }

        failure.map_or(Ok(()), Err)
    }
}

fn action<ValueType: Send + 'static>(
    pending: Arc<Operation>,
    sender: oneshot::Sender<Result<ValueType>>,
    execute: impl FnOnce(&mut Project, &mut Frontend<'_>) -> Result<ValueType> + Send + 'static,
) -> Action {
    Box::new(move |session| {
        let result = pending
            .check()
            .and(session)
            .and_then(|(project, frontend)| execute(project, frontend));

        let is_successful = result.is_ok();

        let deliver: Delivery = Box::new(move |accepted| {
            drop(sender.send(accepted.and_then(|()| pending.check()).and(result)));
        });

        (is_successful, deliver)
    })
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Err(error) = self.stop() {
            tracing::error!(%error, "Could not stop the analysis worker.");
        }
    }
}
