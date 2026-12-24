//! Command-line entry point for Luau projects.

mod allocator;
mod arguments;
mod assets;
mod command;
mod files;
mod finding;
mod interrupt;
mod output;
mod replacement;
mod settings;

use self::command::main;
