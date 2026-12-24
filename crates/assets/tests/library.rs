//! What environments declare, as downloaded from a local server and kept on disk.

mod site;

use std::{
    error::Error,
    fs::{self, File},
    path::PathBuf,
    thread,
    time::{Duration, Instant, SystemTime},
};

use instar_assets::Library;
use instar_project::{Classes as _, Launch, Project, Security};
use instar_types::{Assets as _, evaluate};
use site::Site;
use tempfile::TempDir;

type Result<Value = ()> = std::result::Result<Value, Box<dyn Error + Send + Sync>>;

const PROFILE: [&str; 2] = ["roblox/metadata.json", "roblox/none.d.luau"];

const NONE: [&str; 0] = [];

struct Setup {
    site: Site,
    cache: TempDir,
}

impl Setup {
    fn new() -> Result<Self> {
        Ok(Self {
            site: Site::new()?,
            cache: TempDir::new()?,
        })
    }

    fn library(&self) -> Library {
        Library::new(&self.site.address, Some(self.cache.path().to_owned()))
    }

    fn age(&self, name: &str, hours: u64) -> Result {
        File::options()
            .write(true)
            .open(self.cache.path().join(name))?
            .set_modified(SystemTime::now() - Duration::from_hours(hours))?;

        Ok(())
    }
}

fn gravity(library: &Library) -> Result<bool> {
    Ok(library
        .roblox(Security::None)?
        .declarations
        .contains("Gravity: string"))
}

fn project(files: &[(&str, &str)]) -> Result<(TempDir, Project, PathBuf)> {
    let folder = TempDir::new()?;

    for (name, text) in files {
        fs::write(folder.path().join(name), text)?;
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

    let input = project.root().join("input.luau");

    Ok((folder, project, input))
}

#[test]
fn files_download_once() -> Result {
    let setup = Setup::new()?;
    let library = setup.library();
    let roblox = library.roblox(Security::None)?;

    assert_eq!(roblox.enumerations[0].items, ["Grass", "Sand"]);
    assert_eq!(roblox.deprecations[0].replacement, "Pull");
    assert_eq!(setup.site.requests(), PROFILE);

    library.roblox(Security::None)?;
    setup.library().roblox(Security::None)?;

    assert_eq!(setup.site.requests(), NONE);

    Ok(())
}

#[test]
fn simultaneous_requests_share_a_download() -> Result {
    let setup = Setup::new()?;
    let library = setup.library();

    thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| library.is_service("Workspace"));
        }
    });

    assert_eq!(setup.site.requests(), PROFILE);

    Ok(())
}

#[test]
fn old_files_refresh_in_the_background() -> Result {
    let setup = Setup::new()?;
    setup.library().roblox(Security::None)?;
    setup.age("roblox/none.json", 13)?;

    let text = fs::read_to_string("tests/fixtures/site/roblox/none.d.luau")?;

    setup.site.replace(
        "roblox/none.d.luau",
        &text.replace("Gravity: number", "Gravity: string"),
    );

    assert!(!gravity(&setup.library())?);

    let start = Instant::now();

    while !gravity(&setup.library())? {
        assert!(start.elapsed() < Duration::from_secs(10), "no refresh");
        thread::sleep(Duration::from_millis(5));
    }

    Ok(())
}

#[test]
fn expired_files_are_replaced_when_possible() -> Result {
    let setup = Setup::new()?;
    setup.library().roblox(Security::None)?;
    setup.age("roblox/none.json", 24 * 8)?;

    let text = fs::read_to_string("tests/fixtures/site/roblox/none.d.luau")?;
    let text = text.replace("Gravity: number", "Gravity: string");

    setup.site.remove("roblox/none.d.luau");
    assert!(!gravity(&setup.library())?);

    setup.site.replace("roblox/none.d.luau", &text);
    assert!(gravity(&setup.library())?);

    Ok(())
}

#[test]
fn damaged_files_are_replaced() -> Result {
    let setup = Setup::new()?;
    fs::create_dir(setup.cache.path().join("roblox"))?;
    fs::write(setup.cache.path().join("roblox/none.json"), "{")?;

    assert!(setup.library().is_service("Workspace"));
    assert_eq!(setup.site.requests(), PROFILE);
    assert!(setup.library().is_service("Workspace"));
    assert_eq!(setup.site.requests(), NONE);

    Ok(())
}

#[test]
fn files_that_disagree_are_not_kept() -> Result {
    let setup = Setup::new()?;

    let text = fs::read_to_string("tests/fixtures/site/roblox/none.d.luau")?;

    for (declared, replacement, expected) in [
        (
            "type Workspace extends",
            "type Workshop extends",
            "Nothing declares `Workspace`.",
        ),
        (
            "Fallen Parts",
            "Parts",
            "Nothing declares `Workspace.Fallen Parts`.",
        ),
        (
            "Enum.Material",
            "Enum.Shape",
            "Nothing describes `Enum.Shape`.",
        ),
        ("declare game", "declare", "Expected call arguments."),
    ] {
        setup
            .site
            .replace("roblox/none.d.luau", &text.replace(declared, replacement));

        let message = setup
            .library()
            .roblox(Security::None)
            .map_or_else(|error| error.to_string(), |_| "no error".to_owned());

        assert!(message.contains(expected), "{message}");
    }

    assert!(!setup.cache.path().join("roblox/none.json").exists());

    Ok(())
}

#[test]
fn failures_are_not_repeated_at_once() -> Result {
    let setup = Setup::new()?;
    setup.site.remove("roblox/none.d.luau");

    let library = setup.library();

    for _ in 0..3 {
        assert!(!library.is_service("Workspace"));
    }

    assert_eq!(
        setup
            .site
            .requests()
            .iter()
            .filter(|name| *name == "roblox/none.d.luau")
            .count(),
        1
    );

    Ok(())
}

#[test]
fn members_are_inherited() -> Result {
    let setup = Setup::new()?;
    let library = setup.library();

    for (class, name, expected) in [
        ("Workspace", "Gravity", true),
        ("Workspace", "Fallen Parts", true),
        ("Workspace", "FindFirstChild", true),
        ("Workspace", "ClassName", true),
        ("Instance", "Gravity", false),
        ("Missing", "Name", false),
    ] {
        assert_eq!(library.has_member(class, name), expected, "{class}.{name}");
    }

    assert!(library.is_service("Workspace"));
    assert!(!library.is_service("Instance"));

    Ok(())
}

#[test]
fn refreshing_replaces_every_file() -> Result {
    let setup = Setup::new()?;
    let paths = setup.library().refresh()?;

    assert_eq!(paths.len(), 6);
    assert!(paths.iter().all(|path| path.is_file()));

    Ok(())
}

#[test]
fn names_come_from_every_environment() -> Result {
    let setup = Setup::new()?;
    let library = setup.library();

    let (_folder, project, input) = project(&[
        (
            "instar.toml",
            "globals = [\"extra\"]\ndefinitions = [\"engine.d.luau\"]\n[lint]\nunknown_global = \"warn\"\n",
        ),
        (
            "engine.d.luau",
            "declare engine: Handle\ntype Handle = number\n",
        ),
        ("input.luau", "--!nocheck\nprint(engine, extra, game)\n"),
    ])?;

    let names = library.names(&project, &input)?;
    let file = project.file(&input)?;
    let settings = project.settings(&input)?;

    let findings: Vec<_> = instar_lint::check(&file, &settings.lint, &names.symbols)
        .map_err(|error| error.message)?
        .into_iter()
        .map(|finding| finding.message)
        .collect();

    assert_eq!(findings, ["Nothing defines `game`."]);
    assert_eq!(setup.site.requests(), NONE);

    Ok(())
}

#[test]
fn kept_names_follow_the_declarations() -> Result {
    let setup = Setup::new()?;

    let (_folder, project, input) =
        project(&[("instar.toml", "roblox = true\n"), ("input.luau", "")])?;

    let has_names = |names: [&str; 2]| {
        let found = setup.library().names(&project, &input)?;

        Ok::<_, Box<dyn Error + Send + Sync>>(
            names.map(|name| found.symbols.has_value(name.as_bytes())),
        )
    };

    let kept = setup.cache.path().join("roblox/names/none.json");

    assert_eq!(has_names(["game", "added"])?, [true, false]);
    assert_eq!(has_names(["game", "added"])?, [true, false]);
    assert!(kept.is_file());

    fs::write(
        &kept,
        fs::read_to_string(&kept)?.replace("\"game\"", "\"kept\""),
    )?;

    assert_eq!(has_names(["game", "kept"])?, [false, true]);

    fs::write(&kept, "{")?;
    assert_eq!(has_names(["game", "kept"])?, [true, false]);

    let profile = setup.cache.path().join("roblox/none.json");
    let text = fs::read_to_string(&profile)?;
    fs::write(&profile, text.replace("declare game:", "declare added:"))?;

    assert_eq!(has_names(["game", "added"])?, [false, true]);
    assert_eq!(has_names(["game", "added"])?, [false, true]);
    assert_eq!(setup.site.requests(), PROFILE);

    Ok(())
}

#[test]
fn mistakes_in_definitions_have_places() -> Result {
    let setup = Setup::new()?;

    let (_folder, project, input) = project(&[
        ("instar.toml", "definitions = [\"engine.d.luau\"]\n"),
        ("engine.d.luau", "declare engine:\n"),
        ("input.luau", ""),
    ])?;

    let names = setup.library().names(&project, &input)?;
    let paths: Vec<_> = names.problems.iter().map(|problem| &problem.path).collect();

    assert_eq!(paths, [&Some(project.root().join("engine.d.luau"))]);

    Ok(())
}

#[test]
fn documentation_prefers_custom_files() -> Result {
    let setup = Setup::new()?;
    let library = setup.library();

    let (_folder, project, input) = project(&[
        (
            "instar.toml",
            "roblox = true\ndefinitions = [\"first.json\", \"second.json\"]\n",
        ),
        (
            "first.json",
            r#"{"@engine/global/a": "First.", "@engine/global/b": {"documentation": "Other."}, "@engine/global/c": "@engine/global/c"}"#,
        ),
        (
            "second.json",
            r#"{"@engine/global/a": "Second.", "@luau/global/print": "Custom."}"#,
        ),
        ("input.luau", ""),
    ])?;

    for (symbol, expected) in [
        ("@project/global/a", Some("Second.")),
        ("@project/global/b", Some("Other.")),
        ("@project/global/c", None),
        ("@luau/global/print", Some("Custom.")),
        ("@roblox/globaltype/Alias", Some("Base of every class.")),
        ("@roblox/globaltype/Missing", None),
    ] {
        let found = library.documentation(&project, &input, symbol)?;

        assert_eq!(
            found.as_ref().map(|found| found.text.as_str()),
            expected,
            "{symbol}"
        );
    }

    let function = library
        .documentation(
            &project,
            &input,
            "@roblox/globaltype/Instance.FindFirstChild",
        )?
        .ok_or("no documentation")?;

    assert_eq!(function.parameters[0].name, "name");
    assert_eq!(function.returns.len(), 1);

    Ok(())
}
