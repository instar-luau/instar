//! Expected edits for valid renames and diagnostics for rejected ones.

use std::{fs, path::Path};

use datatest_stable::{Result, harness};
use instar_core::analysis::analyze;
use serde::Deserialize;

#[derive(Deserialize)]
struct Request {
    line: usize,
    column: usize,
    name: String,
}

fn fixtures(input: &Path) -> Result<()> {
    let source = fs::read_to_string(input)?;
    let directory = input.parent().expect("fixture directory");
    let request: Request = toml::from_str(&fs::read_to_string(directory.join("request.toml"))?)?;

    let offset = source
        .split_inclusive('\n')
        .take(request.line - 1)
        .map(str::len)
        .sum::<usize>()
        + request.column
        - 1;

    match analyze(source.as_str()).rename(offset, &request.name) {
        Ok(mut edits) => {
            edits.sort_by_key(|edit| edit.range.start);
            let mut output = source;

            for edit in edits.iter().rev() {
                output.replace_range(edit.range.clone(), &edit.replacement);
            }

            let expected = fs::read_to_string(directory.join("expected.luau"))?;
            assert_eq!(output, expected, "{}", input.display());
        }

        Err(error) => {
            let expected = fs::read_to_string(directory.join("expected.txt"))?;
            assert_eq!(format!("{error}\n"), expected, "{}", input.display());
        }
    }

    Ok(())
}

harness! {
    { test = fixtures, root = "tests/fixtures/rename", pattern = r"(^|/)input\.luau$" },
}
