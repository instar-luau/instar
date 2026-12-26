//! Type checking of Luau projects.

#[expect(
    unreachable_pub,
    clippy::inline_modules,
    reason = "CXX generates FFI items"
)]
mod bridge;

mod builtins;
mod checker;
mod environment;
mod error;
mod evaluation;
mod finding;
mod flags;
mod graph;
mod groups;
mod monitor;
mod session;
mod shapes;
mod view;

use libmimalloc_sys as _;

pub use self::{
    bridge::native::{
        Aspect, Builtin, Class, Context, Deprecation, Enumeration, Fit, HintKind, Parameter,
        Parentheses, Property, Restriction, Suggestion, SuggestionKind, Suggestions,
    },
    builtins::builtins,
    checker::Checker,
    environment::{Assets, CUSTOM, Roblox, services},
    error::Error,
    evaluation::evaluate,
    finding::{Finding, Kind, Outcome},
    monitor::Monitor,
    view::{Cursor, Declaration, Description, Hint, Signature, View},
};
