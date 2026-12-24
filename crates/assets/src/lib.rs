//! What Roblox and custom environments declare, downloaded once and kept on disk.

mod catalog;
mod derived;
mod error;
mod library;
mod names;
mod profile;
mod remote;
mod slot;
mod source;
mod store;

pub use self::{
    catalog::{Documentation, Parameter},
    error::Error,
    library::{Library, is_symbol},
    names::Names,
    profile::verify,
};
