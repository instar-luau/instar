//! Flags, which the whole process shares, so they are tested in one of their own.

mod session;

use std::{error::Error, fs, time::Duration};

use serde_json::{Value, json};
use session::Editor;

const MOMENT: Duration = Duration::from_millis(400);
const CLASS: &str = "class Point\n\tpublic x: number\nend\n";

#[test]
fn flags_apply_whenever_they_change() -> Result<(), Box<dyn Error>> {
    let settings =
        |is_enabled: bool| format!("[flags]\nDebugLuauUserDefinedClasses = {is_enabled}\n");

    let mut editor = Editor::start(
        |root| {
            fs::write(root.join("instar.toml"), settings(true))?;

            Ok(fs::write(root.join("main.luau"), CLASS)?)
        },
        true,
        &Value::Null,
        &json!({}),
    )?;

    editor.settle(MOMENT)?;
    editor.open("main.luau", CLASS);

    assert_eq!(editor.checked("main.luau")?, Vec::<String>::new());

    fs::write(editor.path("instar.toml"), settings(false))?;
    editor.wait(|editor| !editor.mistakes("main.luau").is_empty())?;

    fs::write(editor.path("instar.toml"), settings(true))?;
    editor.wait(|editor| editor.mistakes("main.luau").is_empty())?;
    editor.settle(MOMENT)?;

    editor.change(
        "main.luau",
        &json!([{ "text": "local value: number = nil\n" }]),
    );

    assert_eq!(editor.checked("main.luau")?.len(), 1);
    assert_eq!(editor.messages, Vec::<String>::new());

    editor.stop()
}
