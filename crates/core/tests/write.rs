//! Guarded replacement checks for write fixtures.

use std::{fs, path::Path};

use datatest_stable::{Result, harness};
use instar_core::workspace::replace;

fn fixtures(input: &Path) -> Result<()> {
    let current = fs::read_to_string(input)?;
    let directory = input.parent().expect("fixture directory");
    let original = fs::read_to_string(directory.join("original.luau"))?;
    let proposed = fs::read_to_string(directory.join("proposed.luau"))?;
    let destination = tempfile::tempdir()?;
    let path = destination.path().join("input.luau");
    fs::write(&path, &current)?;

    assert_eq!(
        replace(&path, &original, &proposed).is_ok(),
        current == original,
        "{}",
        input.display()
    );

    let expected = fs::read_to_string(directory.join("expected.luau"))?;
    assert_eq!(fs::read_to_string(&path)?, expected, "{}", input.display());

    Ok(())
}

harness! {
    { test = fixtures, root = "tests/fixtures/write", pattern = r"(^|/)input\.luau$" },
}
