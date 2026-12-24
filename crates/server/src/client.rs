use crossbeam_channel::Sender;
use gen_lsp_types::{MessageType, Notification, ShowMessageNotification, ShowMessageParams};
use lsp_server::Message;
use serde_json::Value;

use super::{Encoding, Error, tokens::History};

pub(crate) struct Client {
    sender: Sender<Message>,
    capabilities: Value,
    pub(crate) encoding: Encoding,
    pub(crate) tokens: History,
}

impl Client {
    pub(crate) fn new(sender: Sender<Message>, capabilities: Value) -> Self {
        Self {
            sender,
            encoding: Encoding::negotiate(&capabilities),
            tokens: History::default(),
            capabilities,
        }
    }

    pub(crate) fn supports(&self, pointer: &str) -> bool {
        self.capability(pointer).and_then(Value::as_bool) == Some(true)
    }

    pub(crate) fn accepts(&self, pointer: &str, value: &str) -> bool {
        self.capability(pointer)
            .and_then(Value::as_array)
            .is_some_and(|values| values.iter().any(|known| known == value))
    }

    pub(crate) fn capability(&self, pointer: &str) -> Option<&Value> {
        self.capabilities.pointer(pointer)
    }

    pub(crate) fn send(&self, message: impl Into<Message>) {
        drop(self.sender.send(message.into()));
    }

    pub(crate) fn notify<Kind: Notification>(&self, parameters: Kind::Params) {
        self.send(lsp_server::Notification::new(
            Kind::METHOD.to_string(),
            parameters,
        ));
    }

    pub(crate) fn show(&self, kind: MessageType, message: String) {
        self.notify::<ShowMessageNotification>(ShowMessageParams { kind, message });
    }

    pub(crate) fn fail(&self, error: &Error) {
        tracing::error!("{error}");
        self.show(MessageType::Error, error.to_string());
    }
}
