//! Flags, which the whole process shares, so they are tested in one of their own.

mod roblox;

use std::{error::Error, fs};

use instar_project::{Launch, Project, Purpose};
use instar_types::{Checker, Error as Failure, Monitor, evaluate};
use roblox::Reflection;
use tempfile::TempDir;

fn project(flags: &[(&str, &str)]) -> Result<(TempDir, Project), Box<dyn Error>> {
    let folder = TempDir::new()?;

    for (name, setting) in flags {
        let inner = folder.path().join(name);
        fs::create_dir(&inner)?;

        fs::write(
            inner.join("main.luau"),
            "class Point\n\tpublic x: number\nend\n",
        )?;

        fs::write(inner.join("instar.toml"), format!("[flags]\n{setting}\n"))?;
    }

    let project = Project::open(
        folder.path(),
        Launch {
            files: Vec::new(),
            overrides: Vec::new(),
            evaluate,
            is_shallow: false,
        },
    )?;

    Ok((folder, project))
}

#[test]
fn flags_apply_to_every_folder() -> Result<(), Box<dyn Error>> {
    const CLASSES: &str = "DebugLuauUserDefinedClasses = true";

    let assets = Reflection::new()?;

    let check = |checker: &mut Checker, flags: &[(&str, &str)]| {
        let (_folder, project) = project(flags)?;
        let files = project.select(&[], Purpose::Check)?;
        let outcome = checker.check(&project, &assets, &files, &Monitor::default())?;

        Ok::<_, Box<dyn Error>>(outcome.findings.len())
    };

    let mut first = Checker::new(false);
    assert_eq!(check(&mut first, &[("a", CLASSES), ("b", CLASSES)])?, 0);

    let is_conflict = |result: Result<usize, Box<dyn Error>>| {
        result.is_err_and(|error| matches!(error.downcast_ref(), Some(Failure::Flags)))
    };

    let mut second = Checker::new(false);
    assert!(is_conflict(check(&mut second, &[("a", "")])));

    assert!(is_conflict(check(&mut first, &[("a", CLASSES), ("b", "")])));

    drop(first);
    assert_ne!(check(&mut second, &[("a", "")])?, 0);

    let unknown = check(&mut second, &[("a", "LuauImaginary = true")]);
    assert!(unknown.is_err_and(|error| error.to_string().contains("LuauImaginary")));

    Ok(())
}
