use std::ops::Range;

use super::{Change, File};

/// Replacement for part of a file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Edit {
    /// Byte range in the whole text.
    pub range: Range<usize>,

    /// Text to put there.
    pub replacement: String,
}

impl Edit {
    /// Returns the lines to replace to turn a text into another one, or nothing if they are the same.
    #[must_use]
    pub fn between(old: &str, new: &str) -> Option<Self> {
        if old == new {
            return None;
        }

        let change = Change::new(old, new);
        let bytes = old.as_bytes();

        let start = bytes[..change.start]
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |end| end + 1);

        let is_line = |text: &str, end: usize| end == 0 || text.as_bytes()[end - 1] == b'\n';

        let rest = if is_line(old, change.old_end) && is_line(new, change.new_end) {
            0
        } else {
            bytes[change.old_end..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(bytes.len() - change.old_end, |end| end + 1)
        };

        Some(Self {
            range: start..change.old_end + rest,
            replacement: new[start..change.new_end + rest].to_owned(),
        })
    }

    /// Removes a statement, along with its line if nothing else is there.
    #[must_use]
    pub fn removal(file: &File, mut range: Range<usize>) -> Self {
        let text = file.text();
        let rest = &text[range.end..];

        if rest.trim_start().starts_with(';') {
            range.end += rest.len() - rest.trim_start().len() + 1;
        }

        let start = text[..range.start].rfind('\n').map_or(0, |end| end + 1);

        let end = text[range.end..]
            .find('\n')
            .map_or(text.len(), |end| range.end + end + 1);

        let is_alone =
            text[start..range.start].trim().is_empty() && text[range.end..end].trim().is_empty();

        Self {
            range: if is_alone { start..end } else { range },
            replacement: String::new(),
        }
    }

    /// Rewrites a text with edits that do not overlap.
    ///
    /// # Panics
    /// Panics if edits overlap or lie outside the text.
    #[must_use]
    pub fn apply(text: &str, mut edits: Vec<Self>) -> String {
        edits.sort_by_key(|edit| (edit.range.start, edit.range.end));

        let mut result = String::with_capacity(text.len());
        let mut position = 0;

        for edit in edits {
            result.push_str(&text[position..edit.range.start]);
            result.push_str(&edit.replacement);
            position = edit.range.end;
        }

        result.push_str(&text[position..]);

        result
    }
}
