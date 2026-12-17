use cxx::UniquePtr;

use crate::{
    bridge::bindings::{
        self, Diagnostic, Exports, Highlight, HintSelector, Import, Occurrence, Position,
        SourceLocation,
    },
    cancellation::Cancellation,
    error::Error,
    host::Context,
    semantic::{Completion, Hint, Hover, Signature},
};

struct Hints {
    module: String,
    start: Position,
    end: Position,
    is_expanded: bool,
    values: Vec<Hint>,
}

/// Caches Luau analysis. Invalidate edited sources before querying them.
pub struct Frontend<'host> {
    native: UniquePtr<bindings::Frontend<'host>>,
    context: &'host Context<'host>,
    hints: Option<Hints>,
}

impl<'host> Frontend<'host> {
    /// Set `should_retain_types` for editor queries such as hover and completion.
    ///
    /// # Errors
    /// Invalid or conflicting process flags, host failure or builtin initialization failure.
    pub fn new(context: &'host Context<'host>, should_retain_types: bool) -> Result<Self, Error> {
        let native = context.complete(bindings::create(context, should_retain_types))?;

        Ok(Self {
            native,
            context,
            hints: None,
        })
    }

    /// Check the module and dependencies. Source errors are returned as diagnostics.
    ///
    /// # Errors
    /// Unavailable inputs or results, timeout or interruption.
    pub fn check(&mut self, module: &str) -> Result<Vec<Diagnostic>, Error> {
        let result = self.native.pin_mut().check(module);

        self.context.complete(result)
    }

    /// Discover exports from syntax, checking only when inference is needed.
    ///
    /// # Errors
    /// Unreadable source, failed inference or interruption.
    pub fn discover(&mut self, module: &str) -> Result<Exports, Error> {
        let result = self.native.pin_mut().discover(module);

        self.context.complete(result)
    }

    /// Check all instances for shared exports and their source dependencies.
    ///
    /// # Errors
    /// Unavailable module, failed return-type inference or interruption.
    pub fn exports(&mut self, module: &str) -> Result<Exports, Error> {
        let result = self.native.pin_mut().exports(module);

        self.context.complete(result)
    }

    /// Schedule the module and dependencies for the next `check`.
    ///
    /// # Errors
    /// Luau cannot resolve or queue the module's instances.
    pub fn queue(&mut self, module: &str) -> Result<(), Error> {
        let result = self.native.pin_mut().queue(module);
        self.context.complete(result)?;

        Ok(())
    }

    /// Strict and nonstrict file checks since construction or `clear`.
    #[must_use]
    pub fn checks(&self) -> usize {
        self.native.checks()
    }

    /// Mark all instances and transitive dependents for rechecking.
    ///
    /// # Errors
    /// Luau cannot invalidate an affected module.
    pub fn invalidate(&mut self, module: &str) -> Result<(), Error> {
        self.hints = None;
        let result = self.native.pin_mut().invalidate(module);
        self.context.complete(result)?;

        Ok(())
    }

    /// After file additions, removals or renames, clear the queue and invalidate changed imports.
    ///
    /// # Errors
    /// Path resolution or dependency invalidation failed.
    pub fn refresh(&mut self) -> Result<(), Error> {
        self.hints = None;
        let result = self.native.pin_mut().refresh();
        self.context.complete(result)?;

        Ok(())
    }

    /// Discard cached modules, settings and declarations; rebuild builtins.
    ///
    /// # Errors
    /// Luau cannot initialize the replacement checker or its builtins.
    pub fn clear(&mut self) -> Result<(), Error> {
        self.hints = None;
        let result = self.native.pin_mut().clear();
        self.context.complete(result)?;

        Ok(())
    }

    /// Look up the hovered type or declaration in each instance.
    ///
    /// # Errors
    /// Missing retained types, failed analysis or invalid hover data.
    pub fn hover(&mut self, module: &str, line: u32, column: u32) -> Result<Vec<Hover>, Error> {
        let result = self.native.pin_mut().hover(module, line, column);

        self.context
            .complete(result)?
            .into_iter()
            .map(Hover::try_from)
            .collect()
    }

    /// Suggest names at a zero-based line and byte column, even in incomplete code.
    ///
    /// # Errors
    /// Missing retained types, failed analysis or invalid suggestion data.
    pub fn completion(
        &mut self,
        module: &str,
        line: u32,
        column: u32,
        should_defer: bool,
    ) -> Result<Vec<Completion>, Error> {
        let result = self
            .native
            .pin_mut()
            .completion(module, line, column, should_defer);

        self.context
            .complete(result)?
            .into_iter()
            .map(Completion::try_from)
            .collect()
    }

    /// Expand a candidate by index at the same cursor. An absent index returns `None`.
    ///
    /// # Errors
    /// Missing retained types, failed analysis, invalid data or duplicate results.
    pub fn completion_detail(
        &mut self,
        module: &str,
        line: u32,
        column: u32,
        index: usize,
    ) -> Result<Option<Completion>, Error> {
        let result = self
            .native
            .pin_mut()
            .completion_detail(module, line, column, index);

        let mut values = self.context.complete(result)?;

        if values.len() > 1 {
            return Err(Error::Native {
                reason: "Luau returned multiple candidates for one completion index.".to_owned(),
            });
        }

        values.pop().map(Completion::try_from).transpose()
    }

    /// Find call overloads and the active parameter.
    ///
    /// # Errors
    /// Missing retained types, failed analysis or inconsistent parameter spans.
    pub fn signatures(
        &mut self,
        module: &str,
        line: u32,
        column: u32,
    ) -> Result<Vec<Signature>, Error> {
        let result = self.native.pin_mut().signatures(module, line, column);

        self.context
            .complete(result)?
            .into_iter()
            .map(Signature::try_from)
            .collect()
    }

    /// Find value declarations, or inferred type declarations with `should_resolve_types`.
    ///
    /// # Errors
    /// Missing retained types, inaccessible source or failed analysis.
    pub fn definitions(
        &mut self,
        module: &str,
        line: u32,
        column: u32,
        should_resolve_types: bool,
    ) -> Result<Vec<SourceLocation>, Error> {
        let result = self
            .native
            .pin_mut()
            .definitions(module, line, column, should_resolve_types);

        self.context.complete(result)
    }

    /// Find occurrences at the cursor and optionally all uses of the same declarations in `module`.
    ///
    /// # Errors
    /// Missing retained types, failed analysis or unavailable reference index.
    pub fn occurrences(
        &mut self,
        module: &str,
        line: u32,
        column: u32,
        include_related: bool,
    ) -> Result<Vec<Occurrence>, Error> {
        let result = self
            .native
            .pin_mut()
            .occurrences(module, line, column, include_related);

        self.context.complete(result)
    }

    /// Find calls whose inferred function originates at the selected declaration.
    ///
    /// # Errors
    /// Analysis or dependency traversal failed.
    pub fn callers(
        &mut self,
        candidates: &[String],
        module: &str,
        line: u32,
        column: u32,
    ) -> Result<Vec<SourceLocation>, Error> {
        let result = self
            .native
            .pin_mut()
            .callers(candidates, module, line, column);

        self.context.complete(result)
    }

    /// Find uses of `declarations` among dependent candidates.
    ///
    /// # Errors
    /// Missing retained types, failed analysis or unavailable reference index.
    pub fn references(
        &mut self,
        candidates: &[String],
        declarations: &[Occurrence],
    ) -> Result<Vec<Occurrence>, Error> {
        let result = self.native.pin_mut().references(candidates, declarations);

        self.context.complete(result)
    }

    /// Collect semantic token roles from every instance of this module.
    ///
    /// # Errors
    /// Missing retained types, failed analysis or unresolved reference data.
    pub fn highlights(&mut self, module: &str) -> Result<Vec<Highlight>, Error> {
        let result = self.native.pin_mut().highlights(module);

        self.context.complete(result)
    }

    /// Validate a rename across `candidates` and return the occurrences to edit.
    ///
    /// # Errors
    /// Missing retained types, invalid names, ambiguous targets, binding capture or failed
    /// analysis.
    pub fn rename(
        &mut self,
        module: &str,
        line: u32,
        column: u32,
        name: &str,
        candidates: &[String],
    ) -> Result<Vec<Occurrence>, Error> {
        let result = self
            .native
            .pin_mut()
            .rename(module, line, column, name, candidates);

        self.context.complete(result)
    }

    /// Collect hints between both endpoints, inclusive. `is_expanded` requests details
    /// immediately.
    ///
    /// # Errors
    /// Missing retained types, failed analysis or invalid hint metadata.
    pub fn hints_range(
        &mut self,
        module: &str,
        start: Position,
        end: Position,
        is_expanded: bool,
    ) -> Result<&[Hint], Error> {
        let hints = match self.hints.take() {
            Some(hints)
                if hints.module == module
                    && hints.start == start
                    && hints.end == end
                    && hints.is_expanded == is_expanded =>
            {
                hints
            }

            _ => {
                let result = self
                    .native
                    .pin_mut()
                    .hints_range(module, start, end, is_expanded);

                let values = self
                    .context
                    .complete(result)?
                    .into_iter()
                    .map(Hint::try_from)
                    .collect::<Result<_, _>>()?;

                Hints {
                    module: module.to_owned(),
                    start,
                    end,
                    is_expanded,
                    values,
                }
            }
        };

        Ok(&self.hints.insert(hints).values)
    }

    /// Expand selected hints by instance, position and kind in one request.
    ///
    /// # Errors
    /// Missing retained types, failed analysis or invalid hint data.
    pub fn hint_subjects(&mut self, selectors: &[HintSelector]) -> Result<Vec<Hint>, Error> {
        let result = self.native.pin_mut().hint_subjects(selectors);

        self.context
            .complete(result)?
            .into_iter()
            .map(Hint::try_from)
            .collect()
    }

    /// Resolve `require` arguments separately for each instance.
    ///
    /// # Errors
    /// Unreadable source, failed resolution or interruption.
    pub fn imports(&mut self, module: &str) -> Result<Vec<Import>, Error> {
        let result = self.native.pin_mut().imports(module);

        self.context.complete(result)
    }

    /// Shortest string path reaching `target` from every instance, or `None` if none exists.
    ///
    /// # Errors
    /// The host cannot load or navigate the instance tree.
    pub fn require_path(&mut self, module: &str, target: &str) -> Result<Option<String>, Error> {
        let result = self.native.pin_mut().require_path(module, target);

        Ok(Some(self.context.complete(result)?).filter(|path| !path.is_empty()))
    }

    /// Handle for interrupting this frontend from another thread.
    #[must_use]
    pub fn cancellation(&self) -> Cancellation {
        Cancellation::new(self.native.cancellation())
    }
}
