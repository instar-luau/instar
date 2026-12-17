//! Luau language server over standard input and output.

mod analysis;
mod configuration;
mod connection;
mod discovery;
mod document;
mod documentation;
mod editing;
mod error;
mod files;
mod hierarchy;
mod navigation;
mod output;
mod paths;
mod presentation;
mod project;
mod runtime;
mod service;
mod suggestions;
mod synchronization;
mod transport;
mod watch;
mod workspace;

pub use self::runtime::run;
