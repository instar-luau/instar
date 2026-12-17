//! Nested exclusions and re-inclusion of files excluded by parents.

use std::{error::Error, fs, process::Command};

const EXECUTABLE: &str = env!("CARGO_BIN_EXE_instar");

#[test]
fn exclusions() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let fixture = directory.path().join("fixtures/conflict/nested");
    fs::create_dir_all(&fixture)?;
    fs::write(directory.path().join("fixtures/conflict/.luaurc"), "{}\n")?;

    fs::write(
        directory.path().join("fixtures/conflict/.config.luau"),
        "return {}\n",
    )?;

    fs::write(fixture.join("source.luau"), "return 1\n")?;
    fs::write(directory.path().join("main.luau"), "return 1\n")?;

    let lint = |flags: &[&str]| {
        Command::new(EXECUTABLE)
            .args(["--color", "never", "lint"])
            .args(flags)
            .arg("--root")
            .arg(directory.path())
            .output()
    };

    let output = lint(&["--exclude", "fixtures/**"])?;
    let stderr = String::from_utf8(output.stderr)?;
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains("Linted 1 file"), "{stderr}");

    let output = lint(&[])?;
    let stderr = String::from_utf8(output.stderr)?;
    assert!(!output.status.success(), "{stderr}");

    assert!(
        stderr.contains("Both `.luaurc` and `.config.luau` exist."),
        "{stderr}"
    );

    Ok(())
}

#[test]
fn reinclusion() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let kept = directory.path().join("vendored/kept");
    let broken = directory.path().join("vendored/broken");
    fs::create_dir_all(&kept)?;
    fs::create_dir_all(&broken)?;

    fs::write(
        directory.path().join("instar.toml"),
        "exclude = [\"vendored/**\"]\n",
    )?;

    fs::write(directory.path().join("main.luau"), "return 1\n")?;
    fs::write(kept.join("instar.toml"), "exclude = []\n")?;
    fs::write(kept.join("source.luau"), "return 1\n")?;
    fs::write(broken.join(".luaurc"), "{}\n")?;
    fs::write(broken.join(".config.luau"), "return {}\n")?;
    fs::write(broken.join("source.luau"), "return 1\n")?;

    let lint = || {
        Command::new(EXECUTABLE)
            .args(["--color", "never", "lint", "--root"])
            .arg(directory.path())
            .output()
    };

    let output = lint()?;
    let stderr = String::from_utf8(output.stderr)?;
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains("Linted 2 files"), "{stderr}");

    fs::write(broken.join("instar.toml"), "exclude = []\n")?;

    let output = lint()?;
    let stderr = String::from_utf8(output.stderr)?;
    assert!(!output.status.success(), "{stderr}");

    assert!(
        stderr.contains("Both `.luaurc` and `.config.luau` exist."),
        "{stderr}"
    );

    Ok(())
}
