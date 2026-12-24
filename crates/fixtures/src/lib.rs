//! Test cases kept in files.
//!
//! A case is a folder with an `input.luau` and an `output.txt` that shows what a crate makes of
//! it. Run the tests with `UPDATE=1` to rewrite the outputs, then review the difference.

mod annotation;
mod expectation;
mod folder;
mod oracle;

pub use self::{
    annotation::{Note, annotate},
    expectation::expect,
    folder::folder,
    oracle::{Record, records},
};
