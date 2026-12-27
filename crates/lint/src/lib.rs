//! Rules that find mistakes in single Luau files.

mod check;
mod context;
mod finding;
mod fix;
mod options;
mod repair;
mod rule;
mod rules;
mod suppression;
mod symbols;
mod typed;

pub use self::{
    check::check,
    finding::Finding,
    fix::{Fix, fix},
    options::{Options, Preset, Severity, Unused},
    repair::repair,
    rule::{Group, Rule},
    suppression::suppress,
    symbols::{Deprecation, Symbols},
    typed::{Report, typed},
};
