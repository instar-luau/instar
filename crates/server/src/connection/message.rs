use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, Sender},
};

use instar_bridge::Frontend;

use tower_lsp_server::{
    gen_lsp_types::Uri,
    jsonrpc::{Error, Result},
};

use super::operation::Operation;

use crate::{
    error::failure,
    project::{Feedback, Project, Snapshot},
    workspace::{History, State},
};

type Source = Box<dyn FnOnce(Result<&mut Project>, u64) + Send>;
type Control = Box<dyn FnOnce(&mut State) + Send>;
pub(super) type Delivery = Box<dyn FnOnce(Result<()>) + Send>;

pub(super) type Action =
    Box<dyn FnOnce(Result<(&mut Project, &mut Frontend<'_>)>) -> (bool, Delivery) + Send>;

pub(crate) enum Target {
    Uri(Uri),
    Snapshot(Box<Snapshot>),
    Discovery(Box<Snapshot>),
}

pub(super) struct Work {
    pub(super) sequence: Option<u64>,
    pub(super) identifier: u64,
    pub(super) snapshot: Snapshot,
    pub(super) history: History,
    pub(super) operation: Arc<Operation>,
    pub(super) action: Action,
}

pub(super) struct Completion {
    pub(super) identifier: u64,
    pub(super) feedback: Option<Feedback>,
    pub(super) is_successful: bool,
    pub(super) deliver: Option<Delivery>,
}

pub(super) enum Message {
    Source {
        uri: Uri,
        operation: Option<Arc<Operation>>,
        execute: Source,
    },

    Query {
        target: Target,
        operation: Arc<Operation>,
        action: Action,
    },

    Control(Control),
    Complete(Completion),
    Stop,
}

#[derive(Clone)]
pub(super) struct Mailbox(Arc<Mutex<Queue>>);

struct Queue {
    revision: u64,
    sequence: u64,
    sender: Sender<(u64, Message)>,
}

impl Mailbox {
    pub(super) fn new() -> (Self, Receiver<(u64, Message)>) {
        let (sender, receiver) = mpsc::channel();

        (
            Self(Arc::new(Mutex::new(Queue {
                sequence: 0,
                revision: 0,
                sender,
            }))),
            receiver,
        )
    }

    pub(super) fn revision(&self) -> u64 {
        self.0
            .lock()
            .expect("Internal error: mailbox is poisoned.")
            .revision
    }

    pub(super) fn is_current(&self, sequence: u64) -> bool {
        self.0
            .lock()
            .expect("Internal error: mailbox is poisoned.")
            .sequence
            == sequence
    }

    pub(super) fn send(&self, message: Message) -> Result<()> {
        self.0
            .lock()
            .expect("Internal error: mailbox is poisoned.")
            .send(message)
    }

    pub(super) fn complete(&self, sequence: Option<u64>, mut completion: Completion) -> Result<()> {
        let mut queue = self.0.lock().expect("Internal error: mailbox is poisoned.");

        let direct = if sequence == Some(queue.sequence) {
            completion.deliver.take()
        } else {
            None
        };

        queue.send(Message::Complete(completion))?;
        drop(queue);

        if let Some(deliver) = direct {
            deliver(Ok(()));
        }

        Ok(())
    }
}

impl Queue {
    fn send(&mut self, message: Message) -> Result<()> {
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or_else(Error::internal_error)?;

        if matches!(
            message,
            Message::Control(_)
                | Message::Source {
                    operation: None,
                    ..
                }
        ) {
            self.revision = self.sequence;
        }

        self.sender.send((self.sequence, message)).map_err(failure)
    }
}
