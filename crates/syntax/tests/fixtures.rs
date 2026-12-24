//! Regions that comments exempt, values of strings, what names refer to and colors.

use std::{fs, path::Path};

use datatest_stable::{Result, harness};
use instar_fixtures::{Note, annotate, expect};
use instar_syntax::{File, HighlightKind, Target, Tool, highlights, regions, string};
use vermis::tree::Tag;

fn read(input: &Path) -> Result<File> {
    Ok(File::new(fs::read_to_string(input)?))
}

fn directives(input: &Path) -> Result<()> {
    let file = read(input)?;
    let mut notes = Vec::new();

    for (tool, name) in [(Tool::Format, "format"), (Tool::Lint, "lint")] {
        match regions(&file, tool) {
            Ok(regions) => notes.extend(regions.into_iter().map(|region| {
                let rules: Vec<_> = region
                    .rules
                    .iter()
                    .map(|rule| &file.text()[rule.clone()])
                    .collect();

                Note {
                    range: region.range,
                    message: format!("{name} off {}", rules.join(" "))
                        .trim_end()
                        .to_owned(),
                }
            })),

            Err(error) => notes.push(Note {
                range: error.range,
                message: format!("{name} error: {}", error.message),
            }),
        }
    }

    expect(
        &input.with_file_name("output.txt"),
        &annotate(file.text(), &notes),
    )
}

fn literals(input: &Path) -> Result<()> {
    let file = read(input)?;
    let tree = file.tree();

    let notes: Vec<_> = tree
        .nodes()
        .filter(|node| matches!(tree.node(*node).tag(), Tag::String))
        .map(|node| Note {
            range: file.node(node),
            message: string(tree, node).map_or_else(
                || "no value".to_owned(),
                |bytes| format!("\"{}\"", bytes.escape_ascii()),
            ),
        })
        .collect();

    expect(
        &input.with_file_name("output.txt"),
        &annotate(file.text(), &notes),
    )
}

fn names(input: &Path) -> Result<()> {
    let file = read(input)?;
    let names = file.names();
    let mut notes = Vec::new();

    for (index, binding) in names.bindings() {
        for used in names.uses(Target::Binding(index)) {
            let origin = binding.name.map_or_else(
                || "self".to_owned(),
                |name| {
                    let start = file.node(name).start;
                    let line = file.text()[..start].matches('\n').count() + 1;

                    format!("line {line}")
                },
            );

            notes.push(Note {
                range: file.node(used.node),
                message: format!("{:?} {:?} from {origin}", used.access, binding.kind),
            });
        }
    }

    for (index, global) in names.globals() {
        for used in names.uses(Target::Global(index)) {
            notes.push(Note {
                range: file.node(used.node),
                message: format!("{:?} global {:?}", used.access, global.space),
            });
        }
    }

    notes.sort_by_key(|note| note.range.start);

    expect(
        &input.with_file_name("output.txt"),
        &annotate(file.text(), &notes),
    )
}

fn colors(input: &Path) -> Result<()> {
    let file = read(input)?;

    let notes: Vec<_> = highlights(&file)
        .into_iter()
        .filter(|highlight| highlight.kind != HighlightKind::Operator)
        .map(|highlight| Note {
            message: format!(
                "{}{}{:?}",
                if highlight.is_declaration { "new " } else { "" },
                if highlight.is_constant {
                    "constant "
                } else {
                    ""
                },
                highlight.kind,
            ),
            range: highlight.range,
        })
        .collect();

    expect(
        &input.with_file_name("output.txt"),
        &annotate(file.text(), &notes),
    )
}

harness! {
    { test = colors, root = "tests/fixtures/colors", pattern = r"input\.luau$" },
    { test = directives, root = "tests/fixtures/directives", pattern = r"input\.luau$" },
    { test = literals, root = "tests/fixtures/literals", pattern = r"input\.luau$" },
    { test = names, root = "tests/fixtures/names", pattern = r"input\.luau$" },
}
