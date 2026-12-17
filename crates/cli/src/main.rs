//! Command-line entry point for Luau projects and editor services.

mod arguments;
mod assets;
mod batch;
mod check;
mod command;
mod execution;
mod format;
mod interrupt;
mod lint;
mod output;
mod paths;

use self::command::main;
