//! Editor data from complete or incomplete Luau source.

mod color;
mod documentation;
mod error;
mod hierarchy;
mod model;
mod rename;
mod source;
mod validation;

pub use self::{
    color::Color,
    error::Error,
    model::{
        Access, Analysis, Binding, BindingKind, Edit, Fold, FoldKind, Import, ImportExpression,
        Link, Occurrence, Outline, Symbol, SymbolKind, Token, TokenKind,
    },
    rename::RenameError,
    source::analyze,
    validation::validate,
};

pub use crate::syntax::{is_identifier, quoted};
