use std::ops::Range;

/// Message about part of a text.
#[derive(Clone, Debug)]
pub struct Note {
    /// Byte range in the text.
    pub range: Range<usize>,

    /// What to write below the range.
    pub message: String,
}

/// Writes messages below the lines that they are about.
///
/// The line where a longer range ends follows its marker.
#[must_use]
pub fn annotate(text: &str, notes: &[Note]) -> String {
    let mut output = String::new();
    let mut start = 0;

    for line in text.split_inclusive('\n') {
        let end = start + line.len();
        let content = line.trim_end_matches(['\n', '\r']);
        let is_last = end == text.len();

        output.push_str(content);
        output.push('\n');

        for Note { range, message } in notes {
            let is_here = range.start >= start && (range.start < end || is_last);

            if !is_here {
                continue;
            }

            let column = (range.start - start).min(content.len());
            let limit = (range.end - start).min(content.len()).max(column);

            output.extend(
                content[..column]
                    .chars()
                    .map(|character| if character == '\t' { '\t' } else { ' ' }),
            );

            output.push_str(&"^".repeat(content[column..limit].chars().count().max(1)));

            if text[range.start..range.end].trim_end().contains('\n') {
                let last = text[..range.end].trim_end().matches('\n').count() + 1;
                output.push_str(" to line ");
                output.push_str(&last.to_string());
                output.push(':');
            }

            output.push(' ');
            output.push_str(message);
            output.push('\n');
        }

        start = end;
    }

    output
}
