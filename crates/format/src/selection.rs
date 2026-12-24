use std::ops::Range;

use instar_syntax::{Edit, Error, File};

use vermis::tree::NodeKind;

use super::{Options, Order, format, statements::lines};

/// Lays out the statements around a byte range, leaving imports in place.
///
/// # Errors
/// The file has a syntax error or a misplaced formatting comment.
pub fn format_range(
    file: &File,
    options: &Options,
    range: &Range<usize>,
) -> Result<Option<Edit>, Error> {
    let options = Options {
        order: Order::Preserve,
        ..options.clone()
    };

    let output = File::new(format(file, &options)?);
    let tree = file.tree();

    for index in tree.nodes() {
        let NodeKind::Block { statements } = tree.node(index).kind() else {
            continue;
        };

        let before = lines(file, tree.list(statements));

        let is_selected = |lines: &Option<Range<usize>>| {
            lines.as_ref().is_some_and(|lines| {
                lines.start < range.end.max(range.start + 1) && range.start < lines.end
            })
        };

        let Some((first, last)) = before
            .iter()
            .position(is_selected)
            .zip(before.iter().rposition(is_selected))
        else {
            continue;
        };

        if before[first..=last].iter().any(Option::is_none) {
            continue;
        }

        let NodeKind::Block { statements } = output.tree().node(index).kind() else {
            continue;
        };

        let after = lines(&output, output.tree().list(statements));

        let covered = |lines: &[Option<Range<usize>>]| {
            Some(lines[first].as_ref()?.start..lines[last].as_ref()?.end)
        };

        let Some((before, after)) = covered(&before).zip(covered(&after)) else {
            continue;
        };

        if is_blank(file, range.start..before.start) && is_blank(file, before.end..range.end) {
            let replacement = &output.text()[after];

            return Ok((file.text()[before.clone()] != *replacement).then(|| Edit {
                range: before,
                replacement: replacement.to_owned(),
            }));
        }
    }

    Ok(None)
}

fn is_blank(file: &File, range: Range<usize>) -> bool {
    file.text()
        .get(range)
        .is_none_or(|text| text.trim().is_empty())
}
