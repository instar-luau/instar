//! Projects after files change on the disk or in an editor.

use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    slice,
};

use instar_fixtures::folder;
use instar_project::{Binding, Classes, Launch, Problem, Project, Purpose, Require};
use instar_syntax::File;
use tempfile::TempDir;

type Result<Value = ()> = std::result::Result<Value, Box<dyn Error>>;

const NONE: [Problem; 0] = [];

struct Unknown;

impl Classes for Unknown {
    fn is_service(&self, _: &str) -> bool {
        false
    }

    fn has_member(&self, _: &str, _: &str) -> bool {
        false
    }
}

struct Folder {
    _directory: TempDir,
    root: PathBuf,
}

impl Folder {
    fn new(files: &[(&str, &str)]) -> Result<Self> {
        let (directory, root) = folder()?;

        let folder = Self {
            _directory: directory,
            root,
        };

        for (name, text) in files {
            folder.write(name, text)?;
        }

        Ok(folder)
    }

    fn write(&self, name: &str, text: &str) -> Result<PathBuf> {
        let path = self.root.join(name);
        fs::create_dir_all(path.parent().ok_or("no parent")?)?;
        fs::write(&path, text)?;

        Ok(path)
    }

    fn open(&self) -> Result<Project> {
        let launch = Launch {
            files: Vec::new(),
            overrides: Vec::new(),
            evaluate: |_, _| Err("Not supported.".to_owned()),
            is_shallow: false,
        };

        Ok(Project::open(&self.root, launch)?)
    }
}

fn imports(project: &Project, path: &Path) -> Result<Vec<Option<String>>> {
    let mut targets = Vec::new();

    for module in project.modules(path)? {
        for import in project.imports(&module, &Unknown)? {
            targets.push(import.module.map(|module| {
                module
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }));
        }
    }

    Ok(targets)
}

fn found(name: &str) -> Vec<Option<String>> {
    vec![Some(name.to_owned())]
}

fn width(project: &Project, path: &Path) -> Result<usize> {
    Ok(project.settings(path)?.format.width.get())
}

fn place(path: &str) -> String {
    format!(r#"{{ "name": "place", "tree": {{ "$path": {path} }} }}"#)
}

#[test]
fn files_appear_and_disappear() -> Result {
    let folder = Folder::new(&[("main.luau", "require(\"./part\")\n")])?;
    let main = folder.root.join("main.luau");
    let before = folder.open()?;
    assert_eq!(imports(&before, &main)?, [None]);

    let part = folder.write("part.luau", "return 1\n")?;
    let after = before.change(slice::from_ref(&part))?;
    assert_eq!(imports(&after, &main)?, found("part.luau"));
    assert_eq!(imports(&before, &main)?, [None], "projects never change");

    assert_eq!(
        after.select(&[], Purpose::Check)?,
        [main.clone(), part.clone()]
    );

    fs::remove_file(&part)?;
    folder.write("part/init.luau", "return 1\n")?;
    let folders = after.change(&[part, folder.root.join("part")])?;
    assert_eq!(imports(&folders, &main)?, found("init.luau"));

    fs::remove_dir_all(folder.root.join("part"))?;
    let gone = folders.change(&[folder.root.join("part")])?;
    assert_eq!(imports(&gone, &main)?, [None]);
    assert_eq!(gone.select(&[], Purpose::Check)?, [main]);

    Ok(())
}

#[test]
fn open_files_hide_the_disk() -> Result {
    let folder = Folder::new(&[
        ("main.luau", "require(\"./part\")\n"),
        ("other.luau", "return 1\n"),
    ])?;

    let main = folder.root.join("main.luau");
    let part = folder.root.join("part.luau");
    let project = folder.open()?;
    assert_eq!(imports(&project, &main)?, [None]);

    let unsaved = project.edit(&part, Some(File::new("return 1\n")))?;
    assert_eq!(imports(&unsaved, &main)?, found("part.luau"));

    let edited = unsaved.edit(&main, Some(File::new("require(\"./other\")\n")))?;
    assert_eq!(imports(&edited, &main)?, found("other.luau"));

    let saved = edited.change(slice::from_ref(&main))?;
    assert_eq!(imports(&saved, &main)?, found("other.luau"));

    let closed = saved.edit(&main, None)?.edit(&part, None)?;
    assert_eq!(imports(&closed, &main)?, [None]);
    assert_eq!(&**closed.file(&main)?.text(), "require(\"./part\")\n");

    Ok(())
}

#[test]
fn late_results_stay_out_of_edited_projects() -> Result {
    let folder = Folder::new(&[
        ("main.luau", "return { old = require(\"./old\") }\n"),
        ("old.luau", "return 1\n"),
        ("new.luau", "return 1\n"),
    ])?;

    let main = folder.root.join("main.luau");
    let before = folder.open()?;

    let edited = File::new("return { new = require(\"./new\") }\n");
    let after = before.edit(&main, Some(edited))?;

    assert_eq!(imports(&before, &main)?, found("old.luau"));
    assert_eq!(before.exports(&main)?.members[0].name, "old");
    assert_eq!(imports(&after, &main)?, found("new.luau"));
    assert_eq!(after.exports(&main)?.members[0].name, "new");

    Ok(())
}

#[test]
fn invalid_settings_keep_their_last_valid_contents() -> Result {
    let folder = Folder::new(&[
        ("main.luau", "return 1\n"),
        ("instar.toml", "format.width = 80\n"),
    ])?;

    let main = folder.root.join("main.luau");
    let settings = folder.root.join("instar.toml");
    let valid = folder.open()?;
    assert_eq!(width(&valid, &main)?, 80);

    folder.write("instar.toml", "format.width = \n")?;
    let invalid = valid.change(slice::from_ref(&settings))?;
    assert_eq!(width(&invalid, &main)?, 80);
    assert_eq!(invalid.problems().len(), 1);

    let still = invalid.change(slice::from_ref(&settings))?;
    assert_eq!(width(&still, &main)?, 80);

    folder.write("instar.toml", "format.width = 90\n")?;
    let fixed = still.change(slice::from_ref(&settings))?;
    assert_eq!(width(&fixed, &main)?, 90);
    assert_eq!(fixed.problems(), NONE);

    fs::remove_file(&settings)?;
    let removed = fixed.change(&[settings])?;
    assert_eq!(width(&removed, &main)?, 120);

    Ok(())
}

#[test]
fn projects_follow_their_files() -> Result {
    let folder = Folder::new(&[
        ("source/main.luau", "return 1\n"),
        ("default.project.json", &place(r#""source""#)),
        (
            "packages.project.json",
            &place(r#"{ "optional": "packages" }"#),
        ),
    ])?;

    let has_instance = |project: &Project, path: &Path| -> Result<bool> {
        let modules = project.modules(path)?;

        Ok(modules.iter().any(|module| module.location.is_some()))
    };

    let main = folder.root.join("source/main.luau");
    let settings = folder.root.join("default.project.json");
    let first = folder.open()?;
    assert!(has_instance(&first, &main)?);

    let package = folder.write("packages/package.luau", "return 1\n")?;
    assert!(!has_instance(&first, &package)?);
    let packages = first.change(&[folder.root.join("packages")])?;

    assert!(
        has_instance(&packages, &package)?,
        "optional folder appeared"
    );

    assert!(!has_instance(&first, &package)?, "projects never change");

    assert_eq!(
        first.modules(&main)?,
        packages.modules(&main)?,
        "same trees are shared"
    );

    folder.write("default.project.json", "{")?;
    let invalid = packages.change(slice::from_ref(&settings))?;
    assert!(has_instance(&invalid, &main)?, "last valid tree stays");
    assert_eq!(invalid.problems().len(), 1);

    folder.write("default.project.json", &place(r#""packages""#))?;
    let moved = invalid.change(&[settings])?;
    assert!(!has_instance(&moved, &main)?);
    assert_eq!(moved.problems(), NONE);

    Ok(())
}

#[test]
fn roblox_follows_the_nearest_project() -> Result {
    let folder = Folder::new(&[
        ("game/default.project.json", &place(r#""source""#)),
        ("game/source/main.luau", "return 1\n"),
        ("game/types.luau", "return 1\n"),
        ("tools/build.luau", "return 1\n"),
    ])?;

    let project = folder.open()?;
    assert!(project.is_roblox(&folder.root.join("game/source/main.luau"))?);
    assert!(project.is_roblox(&folder.root.join("game/types.luau"))?);
    assert!(!project.is_roblox(&folder.root.join("tools/build.luau"))?);

    let settings = folder.write("game/instar.toml", "roblox = false\n")?;
    let project = project.change(&[settings])?;
    assert!(!project.is_roblox(&folder.root.join("game/source/main.luau"))?);

    Ok(())
}

#[test]
fn ignore_files_decide_what_is_checked() -> Result {
    let folder = Folder::new(&[
        ("main.luau", "return 1\n"),
        ("packages/library.luau", "return 1\n"),
    ])?;

    let library = folder.root.join("packages/library.luau");
    let first = folder.open()?;
    assert!(first.is_selected(&library, Purpose::Check)?);

    let rules = folder.write(".gitignore", "packages/\n")?;
    let ignored = first.change(slice::from_ref(&rules))?;
    assert!(!ignored.is_selected(&library, Purpose::Check)?);

    assert!(
        ignored
            .importable()?
            .iter()
            .any(|module| module.is_dependency)
    );

    let settings = folder.write("instar.toml", "exclude = [\"!packages\"]\n")?;
    let kept = ignored.change(&[settings])?;
    assert!(kept.is_selected(&library, Purpose::Check)?);

    fs::remove_file(&rules)?;
    fs::remove_file(folder.root.join("instar.toml"))?;
    let removed = ignored.change(&[rules])?;
    assert!(removed.is_selected(&library, Purpose::Check)?);

    Ok(())
}

#[test]
fn style_follows_the_code() -> Result {
    let folder = Folder::new(&[
        (
            "one.luau",
            "const value = require(\"./two\")\nreturn value\n",
        ),
        ("two.luau", "return 1\n"),
        (
            "three.luau",
            "local value = require(script.Parent.two)\nreturn value\n",
        ),
        (
            "four.luau",
            "const value = require(\"./two\")\nreturn value\n",
        ),
    ])?;

    let project = folder.open()?;
    let style = project.style(&folder.root.join("two.luau"))?;

    assert_eq!(
        (style.binding, style.require),
        (Binding::Const, Require::String)
    );

    let style = project.style(&folder.root.join("three.luau"))?;

    assert_eq!(
        (style.binding, style.require),
        (Binding::Local, Require::Instance)
    );

    let settings = folder.write("instar.toml", "[imports]\nbinding = \"local\"\n")?;
    let project = project.change(&[settings])?;
    let style = project.style(&folder.root.join("two.luau"))?;

    assert_eq!(
        (style.binding, style.require),
        (Binding::Local, Require::String)
    );

    Ok(())
}

#[test]
fn included_projects_share_the_outer_tree() -> Result {
    let folder = Folder::new(&[
        ("inner/source/module.luau", "return 1\n"),
        ("inner/default.project.json", &place(r#""source""#)),
        ("default.project.json", &place(r#""inner""#)),
        ("broken.project.json", &place(r#""missing""#)),
    ])?;

    let module = folder.root.join("inner/source/module.luau");
    let project = folder.open()?;
    assert_eq!(project.modules(&module)?.len(), 1);
    assert_eq!(project.problems().len(), 1);

    let settings = folder.write("default.project.json", &place(r#""inner/source""#))?;
    let project = project.change(&[settings])?;
    assert_eq!(project.modules(&module)?.len(), 2);

    Ok(())
}

#[test]
fn ignored_projects_are_not_read() -> Result {
    let missing = place(r#""missing""#);

    let folder = Folder::new(&[
        ("main.luau", "return 1\n"),
        (".gitignore", "build/\nkept/*\n!kept/default.project.json\n"),
        (".ignore", "!visible/default.project.json\n"),
        ("visible/.gitignore", "*.project.json\n"),
        ("visible/default.project.json", &missing),
        ("visible/other.project.json", &missing),
        ("kept/default.project.json", &missing),
        ("kept/other.project.json", &missing),
        ("build/default.project.json", &missing),
        (".hidden/default.project.json", &missing),
        ("nested/.git/info/exclude", "/default.project.json\n"),
        ("nested/default.project.json", &missing),
        ("nested/inner/default.project.json", &missing),
    ])?;

    let project = folder.open()?;
    assert!(!project.is_roblox(&folder.root.join("main.luau"))?);

    let mut read: Vec<_> = project
        .problems()
        .into_iter()
        .filter_map(|problem| problem.path)
        .collect();

    read.sort();

    assert_eq!(
        read,
        [
            folder.root.join("kept/default.project.json"),
            folder.root.join("nested/inner/default.project.json"),
            folder.root.join("visible/default.project.json"),
        ]
    );

    Ok(())
}

#[test]
fn unrelated_changes_leave_a_project_the_same() -> Result {
    let folder = Folder::new(&[
        ("main.luau", "return 1\n"),
        ("notes.txt", "first\n"),
        (".git/index", "first\n"),
    ])?;

    let main = folder.root.join("main.luau");
    let project = folder.open()?;
    project.select(&[], Purpose::Check)?;
    project.text(&main)?;

    let paths = [
        folder.write("notes.txt", "second\n")?,
        folder.write(".git/index", "second\n")?,
        folder.write(".git/lock", "")?,
        folder.write("main.luau", "return 1\n")?,
    ];

    let same = project.change(&paths)?;
    assert!(same.is_same(&project));
    let edited = folder.write("main.luau", "return 2\n")?;
    let changed = same.change(&[edited])?;
    assert!(!changed.is_same(&project));
    assert_eq!(&*changed.text(&main)?, "return 2\n");
    let added = folder.write("added.luau", "return 1\n")?;
    assert!(!changed.change(&[added])?.is_same(&changed));

    Ok(())
}

#[test]
fn unreadable_files_are_read_again() -> Result {
    let folder = Folder::new(&[("main.luau", "")])?;
    let main = folder.root.join("main.luau");
    fs::write(&main, b"\xff")?;
    let unreadable = folder.open()?;
    unreadable.text(&main).unwrap_err();
    folder.write("main.luau", "return 1\n")?;
    let fixed = unreadable.change(slice::from_ref(&main))?;
    assert!(!fixed.is_same(&unreadable));
    assert_eq!(&*fixed.text(&main)?, "return 1\n");

    Ok(())
}

#[test]
fn files_outside_the_root_are_known() -> Result {
    let outside = Folder::new(&[("shared.toml", "[format]\nwidth = 80\n")])?;
    let folder = Folder::new(&[("main.luau", "return 1\n")])?;
    let settings = outside.root.join("shared.toml");

    let launch = Launch {
        files: vec![settings.clone()],
        overrides: Vec::new(),
        evaluate: |_, _| Err("Not supported.".to_owned()),
        is_shallow: false,
    };

    let project = Project::open(&folder.root, launch)?;
    assert!(project.outside().contains(&settings));
    outside.write("shared.toml", "[format]\nwidth = 90\n")?;
    let changed = project.change(&[settings])?;
    assert_eq!(width(&changed, &folder.root.join("main.luau"))?, 90);

    Ok(())
}
