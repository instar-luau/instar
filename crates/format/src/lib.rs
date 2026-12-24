//! Consistent layout for Luau files.

mod builder;
mod closing;
mod document;
mod engine;
mod imports;
mod insertion;
mod options;
mod organization;
mod printer;
mod quote;
mod selection;
mod statements;

pub use self::{
    closing::close,
    engine::format,
    insertion::Insertion,
    options::{BlankLines, Group, Indentation, LineEnding, Options, Order, Quotes},
    organization::organize,
    selection::format_range,
};
