//! Configured lint rules and validated source corrections.

mod bindings;
mod calls;
mod catalog;
mod context;
mod control;
mod directives;
mod engine;
mod error;
mod expression;
mod finding;
mod fixes;
mod formats;
mod layout;
mod library;
mod settings;
mod symbols;
mod syntax;

pub use self::{
    catalog::rules,
    engine::lint,
    error::{Error, Failure},
    finding::Finding,
    fixes::apply,
    settings::Prepared,
    symbols::{Deprecation, Symbols},
};

pub use crate::edit::Edit;
