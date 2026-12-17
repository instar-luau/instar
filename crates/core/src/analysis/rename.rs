use crate::{
    analysis::{Analysis, BindingKind, Edit, source::resolve},
    syntax::is_identifier,
};

/// Why a lexical rename was rejected.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum RenameError {
    /// No renameable local at the cursor.
    #[error("No renameable lexical binding at this position.")]
    Target,

    /// Invalid identifier or reserved word.
    #[error("The replacement is not a valid Luau identifier.")]
    Name,

    /// Incomplete source prevents checking for capture.
    #[error("Renaming requires a syntactically complete document.")]
    Incomplete,

    /// The rename would change name resolution.
    #[error("The replacement conflicts with or captures another binding.")]
    Conflict,
}

impl Analysis {
    /// Rename a local while preserving value and type resolution.
    ///
    /// # Errors
    /// Rejects incomplete source, invalid names, nonlocal targets and binding conflicts.
    pub fn rename(&self, offset: usize, name: &str) -> Result<Vec<Edit>, RenameError> {
        if !self.resolution.is_complete {
            return Err(RenameError::Incomplete);
        }

        if !is_identifier(name) {
            return Err(RenameError::Name);
        }

        let (index, _) = self.occurrence(offset).ok_or(RenameError::Target)?;
        let binding = &self.bindings[index];

        if !binding.can_rename {
            return Err(RenameError::Target);
        }

        if binding.name == name {
            return Ok(Vec::new());
        }

        if self.bindings.iter().enumerate().any(|(other, candidate)| {
            other != index
                && candidate.name == name
                && self.resolution.scopes[other] == self.resolution.scopes[index]
                && is_type_binding(candidate.kind) == is_type_binding(binding.kind)
        }) {
            return Err(RenameError::Conflict);
        }

        let edits: Vec<_> = binding
            .occurrences
            .iter()
            .map(|occurrence| Edit {
                range: occurrence.range.clone(),
                replacement: name.to_owned(),
            })
            .collect();

        let mut source = self.source.to_string();

        for edit in edits.iter().rev() {
            source.replace_range(edit.range.clone(), &edit.replacement);
        }

        if resolve(&source) != self.resolution {
            return Err(RenameError::Conflict);
        }

        Ok(edits)
    }
}

fn is_type_binding(kind: BindingKind) -> bool {
    matches!(kind, BindingKind::TypeAlias | BindingKind::TypeParameter)
}
