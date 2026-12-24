use std::{cmp::Reverse, ops::Range};

use instar_syntax::{Error, File, Region, Tool, regions};

use super::{LineEnding, Options, builder::Builder, imports::Imports, printer::Printer};

/// Lays out a whole file, keeping the code that comments exempt.
///
/// # Errors
/// The file has a syntax error or a misplaced formatting comment.
pub fn format(file: &File, options: &Options) -> Result<String, Error> {
    if let Some(error) = file.errors().next() {
        return Err(error);
    }

    let regions = regions(file, Tool::Format)?;
    let exempt = exempt(file, &regions);
    let text = &file.text()[file.start()..];

    if exempt.first() == Some(&(0..text.len())) && !text.is_empty() {
        return Ok(file.text().to_string());
    }

    let imports = Imports::new(file, options);
    let document = Builder::new(text, file.tree(), options, &imports, &exempt).build();
    let output = file.text()[..file.start()].to_owned();
    let mut output = Printer::new(text, file.tree(), &exempt, options, &document, output).print();

    let is_open = regions
        .iter()
        .any(|region| is_pair(region) && region.range.end == file.text().len());

    if !is_open && output.len() > file.start() && !output.ends_with('\n') {
        output.push_str(match options.line_ending {
            LineEnding::LineFeed => "\n",
            LineEnding::CarriageReturnLineFeed => "\r\n",
        });
    }

    Ok(output)
}

fn is_pair(region: &Region) -> bool {
    region.range.start == region.comment.end
}

pub(crate) fn exempt(file: &File, regions: &[Region]) -> Vec<Range<usize>> {
    let start = file.start();
    let comments = &file.tree().comments;

    let mut ranges: Vec<_> = regions
        .iter()
        .map(|region| {
            let is_pair = is_pair(region);

            let first = if is_pair {
                region.comment.start
            } else {
                region.range.start
            };

            let last = comments
                .binary_search_by_key(&region.range.end, |comment| start + comment.span().start)
                .ok()
                .filter(|_| is_pair)
                .map_or(region.range.end, |closing| {
                    start + comments[closing].span().end
                });

            first.saturating_sub(start)..last - start
        })
        .collect();

    ranges.sort_by_key(|range| (range.start, Reverse(range.end)));

    ranges.dedup_by(|next, previous| {
        let is_inside = next.start < previous.end;

        if is_inside {
            previous.end = previous.end.max(next.end);
        }

        is_inside
    });

    ranges
}
