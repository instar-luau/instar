//! Luau files parsed once, with every name resolved.

mod ancestry;
mod change;
mod comment;
mod directive;
mod edit;
mod export;
mod expression;
mod field;
mod file;
mod highlight;
mod literal;
mod member;
mod names;
mod outline;
mod receiver;
mod refactor;
mod rename;

pub use self::{
    ancestry::ancestry,
    change::Change,
    comment::comments,
    directive::{Region, Tool, regions},
    edit::Edit,
    export::{Export, ExportedType, Exports, exports},
    expression::{arithmetic, is_require, number, truth, unwrap},
    file::{Error, File, Mode},
    highlight::{Highlight, HighlightKind, highlights},
    literal::{is_name, quoted, string},
    member::{Member, members},
    names::{
        Access, Binding, BindingIndex, BindingKind, Global, GlobalIndex, Names, Scope, ScopeIndex,
        Space, Target, Use,
    },
    outline::{Symbol, SymbolKind, outline},
    receiver::siblings,
    refactor::{Extraction, extract_variable, inline_variable},
    rename::{RenameError, rename},
};
