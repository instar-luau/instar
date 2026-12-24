use instar_syntax::{Edit, File};

use super::{Finding, Options, Symbols, check, fix};

const LIMIT: usize = 10;

/// Applies safe fixes until none is left. A file that cannot be linted stays the same.
#[must_use]
pub fn repair(file: &File, options: &Options, symbols: &Symbols) -> File {
    let mut file = file.clone();

    for _ in 0..LIMIT {
        let edits =
            check(&file, options, symbols).map_or_default(|findings| edits(&file, &findings));

        if edits.is_empty() {
            break;
        }

        file = File::new(Edit::apply(file.text(), edits));
    }

    file
}

fn edits(file: &File, findings: &[Finding]) -> Vec<Edit> {
    let mut edits: Vec<Edit> = Vec::new();

    for finding in findings {
        let Some(fix) = fix(file, finding).into_iter().find(|fix| fix.is_safe) else {
            continue;
        };

        let is_overlapping = fix.edits.iter().any(|new| {
            edits
                .iter()
                .any(|edit| new.range.start <= edit.range.end && edit.range.start <= new.range.end)
        });

        if !is_overlapping {
            edits.extend(fix.edits);
        }
    }

    edits
}
