use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use instar_bridge::Context;

use super::{Error, Workspace, environment, host};
use crate::lint::{self, Symbols};

/// Lint names or a declaration diagnostic.
#[derive(Clone, Debug)]
pub enum SymbolOutcome {
    /// Globals and types visible to the linter.
    Ready(Arc<Symbols>),

    /// Report this error against the declaration file.
    Invalid(InvalidSource),
}

/// Declaration error with the source its offsets refer to.
#[derive(Clone, Debug)]
pub struct InvalidSource {
    /// File containing the invalid declaration.
    pub path: PathBuf,

    /// Exact bytes used during parsing.
    pub text: Arc<str>,

    /// Syntax error relative to `text`.
    pub error: lint::Error,
}

impl Workspace {
    /// Collect builtin and project names. Invalid declarations yield `SymbolOutcome::Invalid`.
    ///
    /// # Errors
    /// Conflicting flags or unavailable configuration or environment files.
    pub fn symbols(&self, module: &str) -> Result<SymbolOutcome, Error> {
        let scope = self.scope(Path::new(module))?;
        let name = environment::identity(self, &scope, Path::new(module))?;

        if let Some(symbols) = scope.symbols.borrow().get(&name) {
            return Ok(symbols.clone());
        }

        let builtins = Context::new(self)
            .builtins(host::flags(&scope.configuration))
            .map_err(Error::Analysis)?;

        let symbols = self.environments.borrow().symbols(
            name.as_deref(),
            &scope.configuration.environment.globals,
            &builtins,
        );

        scope.symbols.borrow_mut().insert(name, symbols.clone());

        Ok(symbols)
    }
}
