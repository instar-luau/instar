use std::ops::Range;

use gen_lsp_types::{SelectionRange, SelectionRangeParams};
use instar_syntax::{File, ancestry};

use super::{Result, Snapshot};

pub(crate) fn selection(
    snapshot: &Snapshot,
    parameters: &SelectionRangeParams,
) -> Result<Option<Vec<SelectionRange>>> {
    let path = snapshot.path(&parameters.text_document.uri)?;
    let file = snapshot.project.file(&path)?;

    let selections = parameters.positions.iter().map(|position| {
        let whole = SelectionRange {
            range: snapshot.range(&file, &(0..file.text().len())),
            parent: None,
        };

        ranges(&file, snapshot.offset(&file, *position))
            .iter()
            .map(|range| snapshot.range(&file, range))
            .fold(whole, |parent, range| {
                if parent.range == range {
                    parent
                } else {
                    SelectionRange {
                        range,
                        parent: Some(Box::new(parent)),
                    }
                }
            })
    });

    Ok(Some(selections.collect()))
}

fn ranges(file: &File, offset: usize) -> Vec<Range<usize>> {
    let tree = file.tree();

    let mut ranges: Vec<_> = ancestry(file, offset)
        .into_iter()
        .map(|node| file.node(node))
        .filter(|range| !range.is_empty())
        .collect();

    ranges.extend(
        tree.comments
            .iter()
            .chain(&tree.tokens)
            .map(|token| file.range(token.span()))
            .find(|range| range.contains(&offset)),
    );

    let mut inner = 0..file.text().len();

    ranges.retain(|range| {
        let is_inside = inner.start <= range.start && range.end <= inner.end;

        if is_inside {
            inner = range.clone();
        }

        is_inside
    });

    ranges
}
