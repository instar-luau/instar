use instar_syntax::{Edit, Error, File, Tool, regions};

use vermis::tree::{ListEntry, NodeKind};

use super::{
    Options,
    engine::exempt,
    imports::{Imports, Run},
    statements::lines,
};

/// Sorts imports, leaving the layout of the code alone.
///
/// # Errors
/// The file has a syntax error or a misplaced formatting comment.
pub fn organize(file: &File, options: &Options) -> Result<Vec<Edit>, Error> {
    if let Some(error) = file.errors().next() {
        return Err(error);
    }

    let exempt = exempt(file, &regions(file, Tool::Format)?);
    let imports = Imports::new(file, options);
    let tree = file.tree();
    let mut edits = Vec::new();

    for index in tree.nodes() {
        if let NodeKind::Block { statements } = tree.node(index).kind() {
            let entries = tree.list(statements);

            edits.extend(
                imports
                    .runs(entries, &exempt)
                    .into_iter()
                    .filter_map(|run| reorder(file, &imports, entries, &run)),
            );
        }
    }

    edits.sort_by_key(|edit| edit.range.start);

    Ok(edits)
}

fn reorder(file: &File, imports: &Imports<'_>, entries: &[ListEntry], run: &Run) -> Option<Edit> {
    if run.order.is_sorted() {
        return None;
    }

    let lines: Vec<_> = lines(file, entries)[run.range.clone()]
        .iter()
        .cloned()
        .collect::<Option<_>>()?;

    let text = file.text();
    let range = lines[0].start..lines[lines.len() - 1].end;

    let ending = if text[range.clone()].contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    let mut replacement = String::with_capacity(range.len());
    let mut previous = None;

    for position in &run.order {
        let offset = position - run.range.start;
        let node = entries[*position].node;

        let has_blank = offset > 0 && lines[offset - 1].end < lines[offset].start;

        if let Some(previous) = previous
            && (has_blank || imports.is_separate(previous, node))
        {
            replacement.push_str(ending);
        }

        replacement.push_str(text[lines[offset].clone()].trim_end_matches(['\r', '\n']));
        replacement.push_str(ending);
        previous = Some(node);
    }

    if !text[range.clone()].ends_with('\n') {
        replacement.truncate(replacement.len() - ending.len());
    }

    Some(Edit { range, replacement })
}
