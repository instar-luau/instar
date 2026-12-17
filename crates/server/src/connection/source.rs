use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender},
    },
};

use tokio_util::sync::CancellationToken;
use tower_lsp_server::jsonrpc::Error;

use super::{
    message::{Completion, Message, Target, Work},
    operation::{Consistency, Operation, Priority},
};

use crate::{
    error::reason,
    files,
    project::{Feedback, Project},
    workspace::{Documents, State},
};

pub(super) struct Ticket {
    root: PathBuf,
    generation: u64,
    invalidation: u64,
    documents: Arc<Documents>,
    events: usize,
}

impl Ticket {
    pub(super) fn capture(state: &State, root: PathBuf) -> Self {
        let project = &state.projects[&root];

        Self {
            root,
            generation: project.generation,
            invalidation: project.invalidation,
            documents: state.documents(),
            events: state.events.len(),
        }
    }

    pub(super) fn is_valid(&self, state: &State) -> bool {
        state.projects.get(&self.root).is_some_and(|project| {
            project.generation == self.generation && project.invalidation == self.invalidation
        }) && Arc::ptr_eq(&self.documents, &state.documents())
    }

    fn is_consistent(&self, state: &State, consistency: Consistency) -> bool {
        match consistency {
            Consistency::Snapshot => state
                .projects
                .get(&self.root)
                .is_some_and(|project| project.invalidation == self.invalidation),

            Consistency::Current => self.is_valid(state),
        }
    }

    fn has_current_observations(&self, state: &State, feedback: &Feedback) -> bool {
        let observations = &feedback.observations;

        state.events[self.events..].iter().all(|event| {
            observations
                .dependencies
                .iter()
                .chain(observations.reload_dependencies.iter())
                .all(|dependency| {
                    if !dependency.starts_with(event) && !event.starts_with(dependency) {
                        return true;
                    }

                    let Some(module) = dependency.to_str() else {
                        return false;
                    };

                    let Some(observed) = feedback.observations.sources.get(module) else {
                        return false;
                    };

                    let open = state.projects.values().find_map(|project| {
                        project
                            .documents
                            .owned()
                            .get(module)
                            .filter(|document| document.version.is_some())
                    });

                    if let Some(document) = open {
                        document.text == *observed
                    } else {
                        fs::read_to_string(dependency)
                            .is_ok_and(|source| source.as_str() == observed.as_ref())
                    }
                })
        })
    }
}

struct Pending {
    is_discovery: bool,
    ticket: Ticket,
    operation: Arc<Operation>,
}

impl Pending {
    fn finish(self, state: &mut State, completion: Completion) {
        let ticket = self.ticket;
        let is_current = ticket.is_valid(state);

        let mut is_valid = is_current || ticket.is_consistent(state, self.operation.consistency);

        if let Some(feedback) = completion.feedback {
            let has_current_observations = ticket.has_current_observations(state, &feedback);
            is_valid &= has_current_observations;

            if let Some(project) = state.projects.get_mut(&ticket.root)
                && project.invalidation == ticket.invalidation
            {
                if !has_current_observations {
                    invalidate(project, &state.events[ticket.events..], &feedback);
                }

                project.accept(
                    feedback,
                    has_current_observations,
                    !self.is_discovery
                        && is_current
                        && is_valid
                        && completion.is_successful
                        && !self.operation.is_cancelled(),
                );
            }
        }

        if let Some(deliver) = completion.deliver {
            deliver(if is_valid {
                Ok(())
            } else {
                Err(Error::content_modified())
            });
        }
    }
}

fn invalidate(project: &mut Project, paths: &[PathBuf], feedback: &Feedback) {
    let mut dependencies = project.reload_dependencies();
    dependencies.extend(feedback.observations.reload_dependencies.iter().cloned());

    let result =
        files::should_reload(project, &paths.iter(), &dependencies, false).and_then(|reload| {
            if reload {
                project.reload()
            } else {
                files::invalidate(project, paths, false)
            }
        });

    if let Err(error) = result {
        tracing::error!(%error, "Could not invalidate changed native dependencies.");

        match project.changed() {
            Ok(()) => project.invalidation = project.generation,

            Err(error) => {
                tracing::error!(%error, "Could not invalidate changed native dependencies.");
            }
        }
    }
}

pub(super) fn run(
    receiver: &Receiver<(u64, Message)>,
    worker: &Sender<Work>,
    discovery: &Sender<Work>,
) {
    let mut state = State::new();
    let mut pending = BTreeMap::<u64, Pending>::new();
    let mut queued = VecDeque::<Work>::new();
    let mut is_busy = false;

    while let Ok((sequence, message)) = receiver.recv() {
        let previous = (!matches!(message, Message::Complete(_))).then(|| state.documents());

        match message {
            Message::Stop => {
                for pending in pending.values() {
                    pending.operation.cancel();
                }

                return;
            }

            Message::Control(execute) => execute(&mut state),

            Message::Source {
                uri,
                operation,
                execute,
            } => {
                let result = state.select(&uri).and_then(|root| {
                    state.synchronize(&root)?;

                    Ok(root)
                });

                match result {
                    Ok(root) => {
                        let project = state
                            .projects
                            .get_mut(&root)
                            .expect("Internal error: source project is missing.");

                        if let Some(operation) = operation {
                            project
                                .workspace
                                .set_cancellation(operation.cancellation.clone());
                        } else {
                            project.workspace.set_cancellation(CancellationToken::new());
                        }

                        execute(Ok(project), sequence);
                        project.workspace.set_cancellation(CancellationToken::new());
                    }

                    Err(error) => execute(Err(error), sequence),
                }
            }

            Message::Query {
                target,
                operation,
                action,
            } => {
                let is_discovery = matches!(target, Target::Discovery(_));

                let snapshot = match target {
                    Target::Uri(uri) => state.select(&uri).and_then(|root| {
                        state.synchronize(&root)?;

                        Ok(state.projects[&root].capture())
                    }),

                    Target::Snapshot(snapshot) | Target::Discovery(snapshot) => {
                        if state.projects.contains_key(&snapshot.root) {
                            Ok(*snapshot)
                        } else {
                            Err(Error::content_modified())
                        }
                    }
                };

                match snapshot {
                    Ok(snapshot) => {
                        let identifier = sequence;

                        let ticket = Ticket {
                            generation: snapshot.generation,
                            invalidation: snapshot.invalidation,
                            ..Ticket::capture(&state, snapshot.root.clone())
                        };

                        let work = Work {
                            sequence: (!is_discovery && ticket.is_valid(&state))
                                .then_some(sequence),
                            identifier,
                            snapshot,
                            history: state.history.clone(),
                            operation: Arc::clone(&operation),
                            action,
                        };

                        pending.insert(
                            identifier,
                            Pending {
                                is_discovery,
                                ticket,
                                operation,
                            },
                        );

                        if is_discovery {
                            if let Err(error) = discovery.send(work) {
                                pending.remove(&identifier);

                                let (_, deliver) =
                                    (error.0.action)(Err(reason("Discovery worker stopped.")));

                                deliver(Ok(()));
                            }
                        } else {
                            queued.push_back(work);
                        }
                    }

                    Err(error) => {
                        let (_, deliver) = action(Err(error));
                        deliver(Ok(()));
                    }
                }
            }

            Message::Complete(completion) => {
                let Some(request) = pending.remove(&completion.identifier) else {
                    if let Some(deliver) = completion.deliver {
                        deliver(Err(Error::request_cancelled()));
                    }

                    continue;
                };

                if !request.is_discovery {
                    is_busy = false;
                }

                request.finish(&mut state, completion);
            }
        }

        if let Some(previous) = previous
            && let Err(error) = state.propagate(&previous)
        {
            tracing::error!(%error, "Could not share edits across workspaces.");

            for request in pending.values() {
                request.operation.cancel();
            }
        }

        for request in pending.values() {
            if !request
                .ticket
                .is_consistent(&state, request.operation.consistency)
            {
                request.operation.cancel();
            }
        }

        while !is_busy {
            let position = queued
                .iter()
                .position(|work| work.operation.priority == Priority::Interactive)
                .unwrap_or(0);

            let Some(mut work) = queued.remove(position) else {
                break;
            };

            let request = &pending[&work.identifier];

            let is_valid = request
                .ticket
                .is_consistent(&state, request.operation.consistency);

            if !is_valid || request.operation.is_cancelled() {
                pending.remove(&work.identifier);

                let accepted = if is_valid {
                    Err(Error::request_cancelled())
                } else {
                    Err(Error::content_modified())
                };

                let (_, deliver) = (work.action)(Err(Error::request_cancelled()));
                deliver(accepted);
                continue;
            }

            work.snapshot
                .published
                .clone_from(&state.projects[&work.snapshot.root].published);

            let identifier = work.identifier;

            if let Err(error) = worker.send(work) {
                pending.remove(&identifier);
                let (_, deliver) = (error.0.action)(Err(reason("Native worker stopped.")));
                deliver(Ok(()));
            } else {
                is_busy = true;
            }
        }

        if pending.is_empty() {
            state.events.clear();
        }
    }
}
