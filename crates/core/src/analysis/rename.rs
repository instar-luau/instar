use std::ops::Range;

use crate::{
    analysis::{Analysis, BindingKind, Edit, source::resolve},
    syntax::is_identifier,
};

/// Local eligible for a rename prompt.
#[derive(Clone, Debug)]
pub struct RenameTarget {
    /// Identifier bytes to select.
    pub range: Range<usize>,

    /// Initial text for the prompt.
    pub name: String,
}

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
    /// Select an explicit local value or type, excluding properties and globals.
    #[must_use]
    pub fn prepare_rename(&self, offset: usize) -> Option<RenameTarget> {
        if !self.resolution.is_complete || !self.source.is_char_boundary(offset) {
            return None;
        }

        self.bindings
            .iter()
            .filter(|binding| binding.can_rename)
            .find_map(|binding| {
                binding
                    .occurrences
                    .iter()
                    .find(|occurrence| occurrence.range.contains(&offset))
                    .map(|occurrence| RenameTarget {
                        range: occurrence.range.clone(),
                        name: binding.name.clone(),
                    })
            })
    }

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

        let target = self.prepare_rename(offset).ok_or(RenameError::Target)?;

        let index = self
            .bindings
            .iter()
            .position(|binding| {
                binding.can_rename
                    && binding
                        .occurrences
                        .iter()
                        .any(|occurrence| occurrence.range == target.range)
            })
            .ok_or(RenameError::Target)?;

        let binding = &self.bindings[index];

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
