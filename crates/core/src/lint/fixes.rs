use std::ops::Range;

use crate::lint::{Edit, Error, Finding, Fix, syntax};

/// Apply each finding's first safe correction, skipping overlaps, and reparse the result.
///
/// # Errors
/// Rejects malformed input, stale or invalid ranges, and corrections producing invalid syntax.
pub fn apply(source: &str, findings: &[Finding]) -> Result<String, Error> {
    let mut proposals: Vec<_> = findings
        .iter()
        .filter_map(|finding| {
            finding
                .fixes
                .iter()
                .find(|fix| fix.is_safe)
                .map(|fix| (finding, fix))
        })
        .collect();

    proposals.sort_by(|(left, _), (right, _)| {
        left.range
            .start
            .cmp(&right.range.start)
            .then_with(|| left.rule.cmp(&right.rule))
    });

    correct(
        source,
        proposals
            .into_iter()
            .map(|(finding, fix)| (finding.range.clone(), fix)),
    )
}

/// Check one correction against its source snapshot and the resulting syntax.
///
/// # Errors
/// Rejects malformed input, stale or invalid ranges, and corrections producing invalid syntax.
pub fn verify(source: &str, range: Range<usize>, fix: &Fix) -> Result<(), Error> {
    correct(source, [(range, fix)]).map(|_| ())
}

fn correct<'fix>(
    source: &str,
    proposals: impl IntoIterator<Item = (Range<usize>, &'fix Fix)>,
) -> Result<String, Error> {
    syntax::parse(source)?;

    let mut accepted: Vec<&Edit> = Vec::new();

    for (range, fix) in proposals {
        let mut edits: Vec<_> = fix.edits.iter().collect();
        edits.sort_by_key(|edit| (edit.range.start, edit.range.end));

        for edit in &edits {
            if source.get(edit.range.clone()) != Some(edit.expected.as_str()) {
                return Err(Error {
                    range: edit.range.clone(),
                    message: "Correction does not match the source snapshot.".to_owned(),
                });
            }
        }

        if edits
            .windows(2)
            .any(|pair| is_overlapping(pair[0], pair[1]))
        {
            return Err(Error {
                range,
                message: "Correction contains overlapping edits.".to_owned(),
            });
        }

        if edits.iter().any(|edit| {
            accepted
                .iter()
                .any(|previous| is_overlapping(edit, previous))
        }) {
            continue;
        }

        accepted.extend(edits);
    }

    accepted.sort_by_key(|edit| (edit.range.start, edit.range.end));
    let mut corrected = source.to_owned();

    for edit in accepted.into_iter().rev() {
        corrected.replace_range(edit.range.clone(), &edit.replacement);
    }

    syntax::parse(&corrected).map_err(|error| Error {
        range: error.range,
        message: format!("Correction produced invalid syntax.\n{}", error.message),
    })?;

    Ok(corrected)
}

pub(super) fn removal(source: &str, span: Range<usize>) -> Edit {
    let line = source[..span.start]
        .rfind('\n')
        .map_or(0, |index| index + 1);

    let ending = source[span.end..]
        .find('\n')
        .map_or(source.len(), |index| span.end + index + 1);

    let range = if source[line..span.start].trim().is_empty()
        && source[span.end..ending].trim().is_empty()
    {
        line..ending
    } else {
        span
    };

    Edit {
        expected: source[range.clone()].to_owned(),
        range,
        replacement: String::new(),
    }
}

fn is_overlapping(left: &Edit, right: &Edit) -> bool {
    left.range.start <= right.range.end
        && right.range.start <= left.range.end
        && (left.range.start < right.range.end && right.range.start < left.range.end
            || left.range.is_empty()
            || right.range.is_empty())
}
