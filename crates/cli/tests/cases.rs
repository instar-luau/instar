//! What commands print and write.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs,
    io::{self, Write as _},
    path::Path,
    process::{Command, Stdio},
};

use datatest_stable::{Result, harness};
use instar_fixtures::expect;
use tempfile::TempDir;
use toml::{Table, Value};

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return Ok(());
    }

    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());

        if entry.file_type()?.is_dir() {
            fs::create_dir(&target)?;
            copy(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }

    Ok(())
}

fn read(root: &Path, directory: &Path, files: &mut BTreeMap<String, String>) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();

        if path.is_dir() {
            read(root, &path, files)?;
        } else {
            let name = path.strip_prefix(root)?.display().to_string();
            files.insert(name.replace('\\', "/"), fs::read_to_string(path)?);
        }
    }

    Ok(())
}

fn normalize(text: &str, root: &Path) -> String {
    let text = text
        .replace(&root.display().to_string(), "ROOT")
        .replace('\u{1b}', "␛")
        .replace("instar.exe", "instar");

    let lines = text.split_inclusive('\n').map(|line| {
        let (line, ending) = line
            .strip_suffix('\n')
            .map_or((line, ""), |line| (line, "\n"));

        match line.rsplit_once(" in ") {
            Some((start, time)) if time.ends_with('s') && time.starts_with(char::is_numeric) => {
                format!("{start} in TIME{ending}")
            }

            _ => format!("{line}{ending}"),
        }
    });

    lines.collect()
}

fn cases(input: &Path) -> Result<()> {
    let directory = input.parent().ok_or("case without a folder")?;
    let case: Table = fs::read_to_string(input)?.parse()?;
    let folder = TempDir::new()?;
    let root = folder.path().canonicalize()?;
    copy(&directory.join("files"), &root)?;

    let mut before = BTreeMap::new();
    read(&root, &root, &mut before)?;

    let arguments = case
        .get("arguments")
        .and_then(Value::as_array)
        .ok_or("case without arguments")?;

    let mut child = Command::new(env!("CARGO_BIN_EXE_instar"))
        .args(arguments.iter().filter_map(Value::as_str))
        .current_dir(&root)
        .env_remove("NO_COLOR")
        .env_remove("CLICOLOR_FORCE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let stdin = case.get("stdin").and_then(Value::as_str);
    let mut pipe = child.stdin.take().ok_or("missing stdin")?;

    if stdin.is_some() {
        pipe.write_all(stdin.unwrap_or_default().as_bytes())?;
    }

    drop(pipe);

    let result = child.wait_with_output()?;
    let status = result.status.code().ok_or("killed by a signal")?;
    let mut output = format!("status {status}\n");

    for (name, bytes) in [("stdout", result.stdout), ("stderr", result.stderr)] {
        if !bytes.is_empty() {
            let text = normalize(&String::from_utf8(bytes)?, &root);
            write!(output, "\n=== {name}\n{text}")?;
        }
    }

    let mut after = BTreeMap::new();
    read(&root, &root, &mut after)?;

    for (name, text) in after {
        if before.get(&name) != Some(&text) {
            write!(output, "\n=== {name}\n{text}")?;
        }
    }

    expect(&directory.join("output.txt"), &output)
}

harness! {
    { test = cases, root = "tests/fixtures", pattern = r"case\.toml$" },
}
