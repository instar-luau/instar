//! Language server that answers questions about Luau projects while it checks them.

mod actions;
mod calls;
mod capabilities;
mod checks;
mod classes;
mod client;
mod colors;
mod completion;
mod diagnostics;
mod document;
mod documentation;
mod encoding;
mod error;
mod event;
mod files;
mod folder;
mod folding;
mod highlighting;
mod hints;
mod hover;
mod imports;
mod layout;
mod links;
mod literal;
mod markup;
mod matching;
mod messages;
mod navigation;
mod opening;
mod paths;
mod progress;
mod protocol;
mod publisher;
mod renaming;
mod routes;
mod selection;
mod server;
mod settings;
mod shortening;
mod signatures;
mod snapshot;
mod subject;
mod symbols;
mod tokens;
mod usage;

pub use self::protocol::{Failure, run, serve};

use self::{
    client::Client,
    document::Document,
    encoding::Encoding,
    error::{Error, Result},
    event::Event,
    settings::Settings,
    snapshot::Snapshot,
};

const STACK_SIZE: usize = 8 << 20;
