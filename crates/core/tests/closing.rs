//! Exact-output checks for closing a block after a typed newline.

use std::{fs, path::Path};

use datatest_stable::{Result, harness};
use instar_core::format::close;

const MARKER: char = '$';

fn fixtures(input: &Path) -> Result<()> {
    let marked = fs::read_to_string(input)?;
    let directory = input.parent().expect("fixture directory");
    let offset = marked.find(MARKER).ok_or("cursor marker")?;
    let mut output = marked.replacen(MARKER, "", 1);

    if let Some(edit) = close(&output, offset) {
        assert!(edit.range.start >= offset, "{}", input.display());
        output.replace_range(edit.range, &edit.replacement);
    }

    output.insert(offset, MARKER);

    let expected = fs::read_to_string(directory.join("expected.luau"))?;
    assert_eq!(output, expected, "{}", input.display());

    Ok(())
}

harness! {
    { test = fixtures, root = "tests/fixtures/closing", pattern = r"(^|/)input\.luau$" },
}
