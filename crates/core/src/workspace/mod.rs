//! Project discovery, import resolution and source overlays.

mod data;
mod discovery;
mod environment;
mod error;
mod generation;
mod host;
mod imports;
mod instances;
mod model;
mod observations;
mod paths;
mod process;
mod selection;
mod source;
mod symbols;
mod write;

pub use self::{
    discovery::{Layers, configuration_files, is_configuration},
    error::Error,
    generation::{GeneratorReporter, Generators},
    imports::ImportStyle,
    instances::Sourcemap,
    model::Workspace,
    observations::Observations,
    paths::{is_module, is_source},
    selection::{Access, Diagnostics, Purpose},
    symbols::{InvalidSource, SymbolOutcome},
    write::replace,
};
