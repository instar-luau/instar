use std::{collections::HashSet, ops::Range};

use super::{Edit, File, Space, is_name};

/// Reason why names in a file cannot change.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum RenameError {
    /// The new name is a keyword or no name at all.
    #[error("This is not a name that Luau allows.")]
    Name,

    /// Syntax errors hide what other names refer to.
    #[error("The syntax errors in this file have to be fixed first.")]
    Syntax,

    /// The new name is taken, so code would refer to something else.
    #[error("The new name is already taken by something else.")]
    Conflict,
}

/// Gives names a new text, unless that changes what any name in the file refers to.
///
/// # Errors
/// The file has syntax errors, or the new name is malformed or taken.
pub fn rename(file: &File, ranges: &[Range<usize>], name: &str) -> Result<Vec<Edit>, RenameError> {
    if !is_name(name) {
        return Err(RenameError::Name);
    }

    if file.errors().len() > 0 {
        return Err(RenameError::Syntax);
    }

    let edits: Vec<_> = ranges
        .iter()
        .map(|range| Edit {
            range: range.clone(),
            replacement: name.to_owned(),
        })
        .collect();

    let renamed = File::new(Edit::apply(file.text(), edits.clone()));

    if is_alike(file, &renamed) {
        Ok(edits)
    } else {
        Err(RenameError::Conflict)
    }
}

fn is_alike(before: &File, after: &File) -> bool {
    let (tree, other) = (before.tree(), after.tree());

    if after.errors().len() > 0 || tree.nodes().len() != other.nodes().len() {
        return false;
    }

    let has_same_targets = tree
        .nodes()
        .all(|node| before.names().target(node) == after.names().target(node));

    has_same_targets && duplicates(after) <= duplicates(before)
}

fn duplicates(file: &File) -> usize {
    let names = file.names();
    let mut types = HashSet::new();
    let mut exports = HashSet::new();

    names
        .bindings()
        .filter(|(_, binding)| {
            let Some(name) = binding.name else {
                return false;
            };

            let text = file.tree().text(name);
            let space = binding.kind.space();

            let is_known_type = space == Space::Type && !types.insert((binding.scope.get(), text));

            let is_known_export = binding.is_exported && !exports.insert((space, text));

            is_known_type || is_known_export
        })
        .count()
}
