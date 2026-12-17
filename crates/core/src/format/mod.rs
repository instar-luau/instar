//! Luau formatting with syntax and comment preservation checks.

mod closing;
mod directives;
mod engine;
mod error;
mod imports;
mod insertion;
mod layout;
mod organize;
mod preservation;
mod range;
mod settings;
mod statements;

pub use self::{
    closing::close,
    engine::format,
    error::{Error, Kind},
    insertion::{Insertion, insertion},
    organize::organize,
    range::range,
    settings::Prepared,
};

pub use crate::edit::Edit;
