//! Checks after changes find what checks from scratch find.

mod roblox;

use std::{
    error::Error,
    fs, iter,
    path::{Path, PathBuf},
    slice,
};

use instar_project::{Launch, Project, Purpose};
use instar_syntax::File;
use instar_types::{Checker, Finding, Monitor, evaluate};
use roblox::Reflection;
use tempfile::TempDir;

type Result<Value = ()> = std::result::Result<Value, Box<dyn Error>>;

const PLACE: &str = r#"{
    "name": "place",
    "tree": {
        "$className": "DataModel",
        "ReplicatedStorage": { "shared": { "$path": "shared" } }
    }
}"#;

struct Watched {
    folder: TempDir,
    project: Project,
    checker: Checker,
    assets: Reflection,
}

impl Watched {
    fn new(files: &[(&str, &str)]) -> Result<Self> {
        let folder = TempDir::new()?;

        for (name, text) in files {
            write(&folder.path().join(name), text)?;
        }

        Ok(Self {
            project: open(folder.path())?,
            checker: Checker::new(false),
            assets: Reflection::new()?,
            folder,
        })
    }

    fn check(&mut self) -> Result<Vec<String>> {
        let found = check(&mut self.checker, &self.project, &self.assets)?;

        let fresh = check(
            &mut Checker::new(false),
            &open(self.folder.path())?,
            &self.assets,
        )?;

        assert_eq!(found, fresh, "a new checker finds the same");

        Ok(found
            .into_iter()
            .map(|finding| {
                let name = finding.path.file_name().unwrap_or_default();

                format!("{}: {}", name.display(), finding.message)
            })
            .collect())
    }

    fn write(&mut self, name: &str, text: &str) -> Result<Vec<String>> {
        let path = self.project.root().join(name);
        write(&path, text)?;
        self.project = self.project.change(&[path])?;

        self.check()
    }

    fn remove(&mut self, name: &str) -> Result<Vec<String>> {
        let path = self.project.root().join(name);
        fs::remove_file(&path)?;
        self.project = self.project.change(&[path])?;

        self.check()
    }
}

fn write(path: &Path, text: &str) -> Result {
    fs::create_dir_all(path.parent().ok_or("folder")?)?;

    Ok(fs::write(path, text)?)
}

fn open(root: &Path) -> Result<Project> {
    Ok(Project::open(
        root,
        Launch {
            files: Vec::new(),
            overrides: Vec::new(),
            evaluate,
            is_shallow: false,
        },
    )?)
}

fn files(project: &Project) -> Result<Vec<PathBuf>> {
    Ok(project.select(&[], Purpose::Check)?)
}

fn check(checker: &mut Checker, project: &Project, assets: &Reflection) -> Result<Vec<Finding>> {
    let outcome = checker.check(project, assets, &files(project)?, &Monitor::default())?;

    Ok(outcome.findings)
}

#[test]
fn edits_reach_importing_files() -> Result {
    const MISMATCH: &str = "main.luau: Expected this to be 'number', but got 'string'";
    const MISSING: &str = "main.luau: Unknown require: unsupported path";

    let mut watched = Watched::new(&[
        ("value.luau", "return 1"),
        ("middle.luau", "return require(\"./value\")"),
        (
            "main.luau",
            "--!strict\nlocal value: number = require(\"./middle\")",
        ),
    ])?;

    let none: [&str; 0] = [];

    assert_eq!(watched.check()?, none);
    assert_eq!(watched.write("value.luau", "return \"one\"")?, [MISMATCH]);
    assert_eq!(watched.write("value.luau", "return 2")?, none);
    assert_eq!(watched.remove("middle.luau")?, [MISSING]);
    assert_eq!(watched.write("middle.luau", "return \"two\"")?, [MISMATCH]);

    Ok(())
}

#[test]
fn moved_code_keeps_its_errors_in_place() -> Result {
    let mut watched = Watched::new(&[("main.luau", "--!strict\nlocal value: string = 1")])?;

    for lines in 1..4 {
        let shift: String = iter::repeat_n("\n", lines).collect();
        let text = format!("--!strict{shift}local value: string = 1");
        watched.write("main.luau", &text)?;

        let found = check(&mut watched.checker, &watched.project, &watched.assets)?;
        assert_eq!(&text[found[0].range()], "1");
    }

    Ok(())
}

#[test]
fn instances_follow_the_project() -> Result {
    const MAIN: &str = "--!strict\nlocal value: number = require(script.Parent.value)";
    const UNKNOWN: &str = "main.luau: Unknown require: unsupported path";
    const ABSENT: &str = "main.luau: Key 'value' not found in external type 'Folder'";
    const MISMATCH: &str = "main.luau: Expected this to be 'number', but got 'string'";

    let mut watched = Watched::new(&[("default.project.json", PLACE), ("shared/main.luau", MAIN)])?;

    let none: [&str; 0] = [];

    assert_eq!(watched.check()?, [UNKNOWN, ABSENT]);
    assert_eq!(watched.write("shared/value.luau", "return 1")?, none);

    assert_eq!(
        watched.write("shared/value.luau", "return \"one\"")?,
        [MISMATCH]
    );

    assert_eq!(watched.write("shared/other.luau", "return 1")?, [MISMATCH]);
    assert_eq!(watched.remove("shared/value.luau")?, [UNKNOWN, ABSENT]);

    let renamed = PLACE.replace("ReplicatedStorage", "ServerScriptService");
    watched.write("default.project.json", &renamed)?;
    assert_eq!(watched.write("shared/value.luau", "return 1")?, none);

    Ok(())
}

#[test]
fn settings_and_declarations_apply_at_once() -> Result {
    let mut watched = Watched::new(&[
        ("instar.toml", "definitions = [\"engine.d.luau\"]"),
        ("engine.d.luau", "declare engine: number"),
        ("main.luau", "--!strict\nlocal value: string = engine"),
    ])?;

    let none: [&str; 0] = [];
    let mismatch = "main.luau: Expected this to be 'string', but got 'number'";

    assert_eq!(watched.check()?, [mismatch]);

    assert_eq!(
        watched.write("engine.d.luau", "declare engine: string")?,
        none
    );

    for round in 0..12 {
        let text = format!("declare engine: number\ndeclare round{round}: number");
        assert_eq!(watched.write("engine.d.luau", &text)?, [mismatch]);
    }

    watched.write("instar.toml", "globals = [\"engine\"]")?;
    assert_eq!(watched.check()?, none);

    Ok(())
}

#[test]
fn open_files_hide_the_disk() -> Result {
    let mut watched = Watched::new(&[("main.luau", "--!strict\nlocal value: string = 1")])?;
    let path = watched.project.root().join("main.luau");

    let edited = watched.project.edit(
        &path,
        Some(File::new("--!strict\nlocal value: string = \"one\"")),
    )?;

    assert_eq!(check(&mut watched.checker, &edited, &watched.assets)?, []);
    watched.project = edited.edit(&path, None)?;
    assert_eq!(watched.check()?.len(), 1);

    Ok(())
}

#[test]
fn cancelled_checks_can_be_repeated() -> Result {
    let mut watched = Watched::new(&[("main.luau", "--!strict\nlocal value: string = 1")])?;
    let monitor = Monitor::default();
    monitor.cancel();

    let outcome = watched.checker.check(
        &watched.project,
        &watched.assets,
        &files(&watched.project)?,
        &monitor,
    )?;

    assert!(outcome.is_cancelled);
    assert_eq!(watched.check()?.len(), 1);

    Ok(())
}

#[test]
fn unreadable_files_leave_the_rest_checked() -> Result {
    let mut watched = Watched::new(&[(
        "main.luau",
        "--!strict\nlocal value: string = 1\nrequire(\"./broken\")",
    )])?;

    let path = watched.project.root().join("broken.luau");
    fs::write(&path, [0xff, 0xfe])?;
    watched.project = watched.project.change(slice::from_ref(&path))?;

    let outcome = watched.checker.check(
        &watched.project,
        &watched.assets,
        &files(&watched.project)?,
        &Monitor::default(),
    )?;

    assert_eq!(outcome.failures.len(), 1);
    assert_eq!(outcome.findings.len(), 2);

    Ok(())
}
