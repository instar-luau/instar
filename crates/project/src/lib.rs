//! Settings, files, instances, and imports of a Luau project, as of one moment.

mod background;
mod boundary;
mod data;
mod disk;
mod error;
mod explanation;
mod ignores;
mod instances;
mod memo;
mod modules;
mod moves;
mod paths;
mod project;
mod selection;
mod settings;
mod style;
mod verdict;

pub use self::{
    error::{Error, Origin, Problem, causes},
    explanation::{Cause, Entry, Exclusion, Explanation},
    instances::{Instance, Location, Tree},
    modules::{Classes, Import, Module, Navigator, Relocation, Routes, Runtime, Suggestion, Usage},
    paths::{is_source, text},
    project::{Importable, Project},
    settings::{
        Binding, Environment, Evaluate, Flag, Launch, Purpose, Require, Security, Settings, schema,
    },
    style::Style,
};
