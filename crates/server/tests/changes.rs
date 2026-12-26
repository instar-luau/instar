//! What the server shows while files change.

mod session;

use std::{error::Error, fs, path::Path, time::Duration};

use instar_server::Failure;
use serde_json::{Value, json};
use session::Editor;

type Result<Value = ()> = std::result::Result<Value, Box<dyn Error>>;

const MOMENT: Duration = Duration::from_millis(400);
const WRONG: &str = "--!strict\nlocal value: number = \"one\"\nreturn value\n";
const RIGHT: &str = "--!strict\nlocal value: number = 1\nreturn value\n";
const MISTAKE: &str = "1: Expected this to be 'number', but got 'string'";

fn start(files: &[(&str, &str)]) -> Result<Editor> {
    start_with(files, &Value::Null, &json!({}))
}

fn start_with(files: &[(&str, &str)], options: &Value, capabilities: &Value) -> Result<Editor> {
    Editor::start(
        |root| {
            for (name, text) in files {
                let path = root.join(name);

                fs::create_dir_all(path.parent().unwrap_or(root))?;
                fs::write(path, text)?;
            }

            Ok(())
        },
        true,
        options,
        capabilities,
    )
}

fn replace(line: u32, start: u32, end: u32, text: &str) -> Value {
    json!([{
        "range": {
            "start": { "line": line, "character": start },
            "end": { "line": line, "character": end },
        },
        "text": text,
    }])
}

fn write(editor: &Editor, name: &str, text: &str) -> Result {
    let path = editor.path(name);

    fs::create_dir_all(path.parent().ok_or("no parent")?)?;

    Ok(fs::write(path, text)?)
}

fn close(editor: &mut Editor, name: &str) {
    editor.versions.remove(&editor.path(name));

    editor.notify(
        "textDocument/didClose",
        json!({ "textDocument": { "uri": editor.uri(name) } }),
    );
}

fn vanish(mut editor: Editor) -> Result<std::result::Result<(), Failure>> {
    let server = editor.server.take().ok_or("no server")?;

    drop(editor);

    Ok(server.join().map_err(|_panic| "the server panicked")?)
}

#[test]
fn edits_are_checked() -> Result {
    let mut editor = start(&[("main.luau", RIGHT)])?;

    editor.open("main.luau", RIGHT);
    assert_eq!(editor.checked("main.luau")?, [""; 0]);

    editor.change("main.luau", &replace(1, 22, 23, "\"one\""));
    assert_eq!(editor.checked("main.luau")?, [MISTAKE]);

    editor.change("main.luau", &replace(0, 0, 0, "\n\n"));

    assert_eq!(
        editor.checked("main.luau")?,
        ["3: Expected this to be 'number', but got 'string'"]
    );

    editor.change("main.luau", &json!([{ "text": RIGHT }]));
    assert_eq!(editor.checked("main.luau")?, [""; 0]);

    editor.stop()
}

#[test]
fn changes_apply_in_order() -> Result {
    let mut editor = start(&[])?;

    editor.open("main.luau", "return \"\u{1f600}\"\n");

    let change = |start: u32, end: u32, text: &str| {
        json!({
            "range": {
                "start": { "line": 0, "character": start },
                "end": { "line": 0, "character": end },
            },
            "text": text,
        })
    };

    editor.change(
        "main.luau",
        &json!([
            change(10, 10, "ab"),
            change(8, 10, ""),
            change(9, 99, "\"  \nlocal x = 1")
        ]),
    );

    let edits = editor.request(
        "textDocument/formatting",
        json!({
            "textDocument": { "uri": editor.uri("main.luau") },
            "options": { "tabSize": 4, "insertSpaces": false },
        }),
    );

    assert_eq!(
        edits.map_err(|error| error.to_string()),
        Err("Could not format this file. Statement follows a block-ending statement.".to_owned())
    );

    editor.change("main.luau", &replace(1, 0, 99, ""));

    let edits = editor.request(
        "textDocument/formatting",
        json!({
            "textDocument": { "uri": editor.uri("main.luau") },
            "options": { "tabSize": 4, "insertSpaces": false },
        }),
    )?;

    assert_eq!(edits[0]["newText"], "return \"a\"\n");

    editor.stop()
}

#[test]
fn mistakes_stay_while_checking() -> Result {
    let mut editor = start(&[])?;

    editor.open("main.luau", WRONG);
    assert_eq!(editor.checked("main.luau")?, [MISTAKE]);

    editor.change("main.luau", &replace(3, 0, 0, "local x = \n"));
    editor.wait(|editor| editor.mistakes("main.luau").len() > 1)?;

    let mistakes = editor.mistakes("main.luau");

    assert!(mistakes.contains(&MISTAKE.to_owned()), "{mistakes:?}");

    editor.stop()
}

#[test]
fn closed_files_have_no_mistakes() -> Result {
    let mut editor = start(&[("main.luau", WRONG)])?;

    editor.open("main.luau", WRONG);
    assert_eq!(editor.checked("main.luau")?, [MISTAKE]);

    close(&mut editor, "main.luau");
    editor.wait(|editor| editor.mistakes("main.luau").is_empty())?;

    editor.stop()
}

#[test]
fn imports_change_on_the_disk() -> Result {
    let main = "--!strict\nlocal other = require(\"./other\")\nlocal value: number = other\nreturn value\n";
    let mut editor = start(&[("main.luau", main), ("other.luau", "return 1\n")])?;

    editor.open("main.luau", main);
    assert_eq!(editor.checked("main.luau")?, [""; 0]);

    write(&editor, "other.luau", "return \"one\"\n")?;
    editor.wait(|editor| !editor.mistakes("main.luau").is_empty())?;

    assert_eq!(
        editor.mistakes("main.luau"),
        ["2: Expected this to be 'number', but got 'string'"]
    );

    fs::remove_file(editor.path("other.luau"))?;

    editor.wait(|editor| {
        editor
            .mistakes("main.luau")
            .iter()
            .any(|mistake| mistake.contains("Unknown require"))
    })?;

    editor.stop()
}

#[test]
fn open_files_hide_the_disk() -> Result {
    let main = "--!strict\nlocal other = require(\"./other\")\nlocal value: number = other\nreturn value\n";
    let mut editor = start(&[("main.luau", main), ("other.luau", "return 1\n")])?;

    editor.open("main.luau", main);
    editor.open("other.luau", "return \"one\"\n");
    editor.wait(|editor| !editor.mistakes("main.luau").is_empty())?;

    write(&editor, "other.luau", "return 2\n")?;
    editor.settle(MOMENT)?;
    assert_eq!(editor.mistakes("main.luau").len(), 1);

    close(&mut editor, "other.luau");
    editor.wait(|editor| editor.mistakes("main.luau").is_empty())?;

    editor.stop()
}

#[test]
fn settings_files_have_mistakes() -> Result {
    let mut editor = start(&[("instar.toml", "[format]\nwdith = 80\n")])?;

    editor.open("main.luau", RIGHT);
    editor.wait(|editor| !editor.mistakes("instar.toml").is_empty())?;
    assert!(editor.mistakes("instar.toml")[0].starts_with("1: unknown field `wdith`"));

    write(&editor, "instar.toml", "[format]\nwidth = 80\n")?;
    editor.wait(|editor| editor.mistakes("instar.toml").is_empty())?;

    editor.stop()
}

#[test]
fn whole_folders_can_be_checked() -> Result {
    let options = json!({ "diagnostics": "project" });
    let mut editor = start_with(&[("main.luau", WRONG)], &options, &json!({}))?;

    editor.wait(|editor| editor.mistakes("main.luau") == [MISTAKE])?;

    editor.notify(
        "workspace/didChangeConfiguration",
        json!({ "settings": { "instar": { "diagnostics": "open" } } }),
    );

    editor.wait(|editor| editor.mistakes("main.luau").is_empty())?;

    editor.stop()
}

#[test]
fn editors_are_asked_for_settings() -> Result {
    let capabilities = json!({ "workspace": { "configuration": true } });
    let mut editor = start_with(&[("main.luau", WRONG)], &Value::Null, &capabilities)?;

    editor.settings = json!({ "diagnostics": "project" });
    editor.wait(|editor| editor.mistakes("main.luau") == [MISTAKE])?;

    editor.settings = json!({ "diagnostics": "everything" });

    editor.notify(
        "workspace/didChangeConfiguration",
        json!({ "settings": null }),
    );

    editor.wait(|editor| !editor.messages.is_empty())?;

    assert!(
        editor.messages[0].starts_with("The Instar setting `diagnostics` is invalid: "),
        "{:?}",
        editor.messages
    );

    assert_eq!(editor.mistakes("main.luau"), [MISTAKE]);

    editor.stop()
}

#[test]
fn wrong_settings_leave_others_alone() -> Result {
    let options = json!({
        "diagnostics": "project",
        "snippets": "yes",
        "hints": { "obvious": true },
    });

    let mut editor = start_with(&[("main.luau", WRONG)], &options, &json!({}))?;

    editor.wait(|editor| editor.mistakes("main.luau") == [MISTAKE])?;

    assert_eq!(
        editor.messages,
        [
            "There is no Instar setting called `hints.obvious`.",
            "The Instar setting `snippets` is invalid: invalid type: string \"yes\", expected a boolean.",
        ]
    );

    editor.stop()
}

#[test]
fn files_work_without_a_folder() -> Result {
    let mut editor = Editor::start(
        |root: &Path| Ok(fs::write(root.join("other.luau"), "return \"one\"\n")?),
        false,
        &Value::Null,
        &json!({}),
    )?;

    editor.open(
        "main.luau",
        "--!strict\nlocal value: number = require(\"./other\")\nreturn value\n",
    );

    assert_eq!(editor.checked("main.luau")?, [MISTAKE]);

    close(&mut editor, "main.luau");
    editor.wait(|editor| editor.mistakes("main.luau").is_empty())?;

    editor.stop()
}

#[test]
fn folders_come_and_go() -> Result {
    let mut editor = start(&[("inner/main.luau", WRONG)])?;

    editor.open("inner/main.luau", WRONG);
    assert_eq!(editor.checked("inner/main.luau")?, [MISTAKE]);

    let folder = json!([{ "uri": editor.uri("inner"), "name": "inner" }]);

    editor.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "added": folder, "removed": [] } }),
    );

    editor.settle(MOMENT)?;
    assert_eq!(editor.mistakes("inner/main.luau"), [MISTAKE]);

    editor.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "added": [], "removed": folder } }),
    );

    editor.settle(MOMENT)?;
    assert_eq!(editor.mistakes("inner/main.luau"), [MISTAKE]);

    editor.stop()
}

#[test]
fn requests_can_be_cancelled() -> Result {
    let mut editor = start(&[])?;

    editor.open("main.luau", RIGHT);

    let id = editor.ask(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": editor.uri("main.luau") },
            "position": { "line": 1, "character": 7 },
        }),
    );

    editor.notify("$/cancelRequest", json!({ "id": 2 }));

    let response = editor.answer(&id)?;

    assert_eq!(response.error.map(|error| error.code), Some(-32800));

    editor.stop()
}

#[test]
fn unknown_requests_fail() -> Result {
    let mut editor = start(&[])?;

    let error = editor
        .request("textDocument/unknown", json!({}))
        .map_err(|error| error.to_string());

    assert_eq!(
        error,
        Err("`textDocument/unknown` is not supported.".to_owned())
    );

    editor.stop()
}

#[test]
fn editors_can_vanish() -> Result {
    let editor = start(&[])?;

    assert!(matches!(vanish(editor)?, Err(failure) if failure.to_string().starts_with("Lost")));

    Ok(())
}

#[test]
fn commands_change_files() -> Result {
    let text = "local value = 1\nvalue = value\nprint(value)\n";
    let user = "print(counter)\n";

    let mut editor = start(&[
        ("main.luau", text),
        ("user.luau", user),
        ("counter.luau", "return 1\n"),
    ])?;

    editor.open("main.luau", text);
    editor.open("user.luau", user);

    let uri = editor.uri("main.luau");

    let answer = editor.request(
        "workspace/executeCommand",
        json!({ "command": "instar.fixAll", "arguments": [uri] }),
    )?;

    assert_eq!(answer, json!(true));

    assert_eq!(
        editor.edits[0]["changes"][&uri][0]["newText"],
        json!(""),
        "{:?}",
        editor.edits,
    );

    let other = editor.uri("user.luau");

    let answer = editor.request(
        "workspace/executeCommand",
        json!({ "command": "instar.addMissingImports", "arguments": [other] }),
    )?;

    assert_eq!(answer, json!(true));

    assert_eq!(
        editor.edits[1]["changes"][&other][0]["newText"],
        json!("local counter = require(\"./counter\")\n\n"),
        "{:?}",
        editor.edits,
    );

    let answer = editor.request(
        "workspace/executeCommand",
        json!({ "command": "instar.organizeImports", "arguments": [uri] }),
    )?;

    assert_eq!(answer, Value::Null);
    assert_eq!(editor.edits.len(), 2);

    let Err(error) = editor.request(
        "workspace/executeCommand",
        json!({ "command": "nothing", "arguments": [uri] }),
    ) else {
        return Err("an unknown command worked".into());
    };

    assert_eq!(error.to_string(), "There is no command `nothing`.");

    editor.stop()
}

#[test]
fn searches_keep_files_that_were_checked() -> Result {
    let library = "local library = { first = 1, second = 2 }\nreturn library\n";

    let mut editor = start(&[
        ("library.luau", library),
        (
            "one.luau",
            "local library = require(\"./library\")\nprint(library.first, library.second)\n",
        ),
        (
            "two.luau",
            "local library = require(\"./library\")\nprint(library.second)\n",
        ),
    ])?;

    editor.open("library.luau", library);
    editor.checked("library.luau")?;

    for (character, count) in [(18, 2), (29, 3)] {
        let parameters = json!({
            "textDocument": { "uri": editor.uri("library.luau") },
            "position": { "line": 0, "character": character },
            "context": { "includeDeclaration": true },
        });

        let answer = editor.request("textDocument/references", parameters)?;

        assert_eq!(answer.as_array().map(Vec::len), Some(count), "{answer}");
    }

    editor.stop()
}

#[test]
fn searches_follow_later_changes() -> Result {
    fn count(editor: &mut Editor, line: u32) -> Result<Option<usize>> {
        let parameters = json!({
            "textDocument": { "uri": editor.uri("library.luau") },
            "position": { "line": line, "character": 29 },
            "context": { "includeDeclaration": true },
        });

        let answer = editor.request("textDocument/references", parameters)?;

        Ok(answer.as_array().map(Vec::len))
    }

    let library = "local library = { first = 1, second = 2 }\nreturn library\n";
    let user = "local library = require(\"./library\")\nprint(library.second)\n";

    let mut editor = start(&[
        ("library.luau", library),
        ("one.luau", user),
        ("two.luau", user),
        ("other.luau", RIGHT),
    ])?;

    editor.open("library.luau", library);
    editor.open("other.luau", RIGHT);
    editor.checked("library.luau")?;
    assert_eq!(count(&mut editor, 0)?, Some(3));

    editor.change("other.luau", &replace(1, 0, 0, "\n"));
    editor.checked("other.luau")?;
    assert_eq!(count(&mut editor, 0)?, Some(3));

    editor.change("library.luau", &replace(0, 0, 0, "\n"));
    editor.checked("library.luau")?;
    assert_eq!(count(&mut editor, 1)?, Some(3));

    write(&editor, "two.luau", &user.replace("second", "first"))?;
    editor.settle(MOMENT)?;
    assert_eq!(count(&mut editor, 1)?, Some(2));

    fs::remove_file(editor.path("one.luau"))?;
    editor.settle(MOMENT)?;
    assert_eq!(count(&mut editor, 1)?, Some(1));

    editor.stop()
}

#[test]
fn settings_open_on_request() -> Result {
    let capabilities = json!({ "window": { "showDocument": { "support": true } } });
    let command = json!({ "command": "instar.openConfiguration" });
    let mut editor = start_with(&[("inner/a.luau", RIGHT)], &Value::Null, &capabilities)?;

    let answer = editor.request("workspace/executeCommand", command.clone())?;

    assert_eq!(answer, true);
    assert_eq!(editor.opened, [editor.uri("instar.toml")]);

    editor.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({
            "event": {
                "added": [{ "uri": editor.uri("inner"), "name": "inner" }],
                "removed": [],
            },
        }),
    );

    editor.request("workspace/executeCommand", command.clone())?;

    assert_eq!(editor.opened.last(), Some(&editor.uri("inner/instar.toml")));
    editor.stop()?;

    let mut editor = start(&[])?;

    let refusal = editor.request("workspace/executeCommand", command);

    assert_eq!(
        refusal.map_err(|error| error.to_string()),
        Err("The editor cannot open files for a server.".to_owned())
    );

    editor.stop()
}

#[test]
fn editor_settings_are_accepted() -> Result {
    let manifest = fs::read_to_string("../../editors/vscode/package.json")?;
    let manifest: Value = serde_json::from_str(&manifest)?;

    let properties = manifest["contributes"]["configuration"]["properties"]
        .as_object()
        .ok_or("no settings")?;

    let choices = |property: &Value| property["enum"].as_array().map_or(1, Vec::len);
    let count = properties.values().map(choices).max().unwrap_or_default();

    for index in 0..count {
        let mut settings = json!({});

        for (name, property) in properties {
            if property["scope"] == "machine" {
                continue;
            }

            let mut value = &mut settings;

            for field in name.trim_start_matches("instar.").split('.') {
                value = &mut value[field];
            }

            *value = property["enum"]
                .get(index)
                .unwrap_or(&property["default"])
                .clone();
        }

        let mut editor = start_with(&[], &settings, &json!({}))?;

        editor.settle(MOMENT)?;
        assert_eq!(editor.messages, [""; 0], "{settings}");
        editor.stop()?;
    }

    Ok(())
}
