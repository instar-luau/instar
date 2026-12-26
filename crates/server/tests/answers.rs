//! Answers to requests about code in files.
//!
//! Each `$` in `input.luau` is a cursor, or one end of a selection. `case.toml` names the request.

mod session;

use std::{collections::BTreeMap, fmt::Write as _, fs, io, path::Path};

use datatest_stable::{Result, harness};
use instar_fixtures::expect;
use serde_json::{Map, Value, json};
use session::Editor;
use toml::Table;

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let target = to.join(&name);

        if entry.file_type()?.is_dir() {
            fs::create_dir(&target)?;
            copy(&entry.path(), &target)?;
        } else if name != "case.toml" && name != "output.txt" {
            fs::copy(entry.path(), target)?;
        }
    }

    Ok(())
}

fn cursors(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut positions = Vec::new();
    let mut lines = Vec::new();

    for (line, text) in text.split('\n').enumerate() {
        let mut plain = String::new();

        for (index, part) in text.split('$').enumerate() {
            if index > 0 {
                positions.push((line, plain.encode_utf16().count()));
            }

            plain.push_str(part);
        }

        lines.push(plain);
    }

    (lines.join("\n"), positions)
}

fn position(value: &Value, text: &str) -> usize {
    let line = value["line"].as_u64().unwrap_or_default() as usize;
    let character = value["character"].as_u64().unwrap_or_default() as usize;

    let start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
    let mut units = 0;

    text[start..]
        .char_indices()
        .find(|(_, character_at)| {
            let is_there = units >= character;

            units += character_at.len_utf16();

            is_there
        })
        .map_or(text.len(), |(index, _)| start + index)
}

fn apply(text: &str, edits: &[Value]) -> String {
    let mut edits: Vec<_> = edits
        .iter()
        .map(|edit| {
            (
                position(&edit["range"]["start"], text),
                position(&edit["range"]["end"], text),
                edit["newText"].as_str().unwrap_or_default(),
            )
        })
        .collect();

    edits.sort_by_key(|(start, end, _)| (*start, *end));

    let mut text = text.to_owned();

    for (start, end, replacement) in edits.into_iter().rev() {
        text.replace_range(start..end, replacement);
    }

    text
}

struct Case {
    editor: Editor,
    text: String,
    name: String,
}

impl Case {
    fn file(&self, uri: &str) -> (String, String) {
        let uri = self.shorten(uri);
        let name = uri.strip_prefix("ROOT/").unwrap_or(&uri);

        let text = if name == self.name {
            self.text.clone()
        } else {
            fs::read_to_string(self.editor.path(name)).unwrap_or_default()
        };

        (name.to_owned(), text)
    }

    fn shorten(&self, text: &str) -> String {
        text.replace(&self.editor.uri(""), "ROOT")
            .replace(&self.editor.uri("CACHE"), "CACHE")
    }

    fn place(&self, uri: &str, range: &Value) -> String {
        let (name, text) = self.file(uri);
        let start = position(&range["start"], &text);
        let end = position(&range["end"], &text);

        format!(
            "{name}:{}:{} {:?}",
            range["start"]["line"].as_u64().unwrap_or_default() + 1,
            range["start"]["character"].as_u64().unwrap_or_default() + 1,
            text.get(start..end).unwrap_or_default(),
        )
    }

    fn tokens(&self, data: &[Value]) -> Value {
        let legend = &self.editor.capabilities["semanticTokensProvider"]["legend"];

        let numbers: Vec<_> = data
            .iter()
            .map(|number| number.as_u64().unwrap_or_default())
            .collect();

        let mut line = 0;
        let mut character = 0;

        numbers
            .chunks(5)
            .filter_map(|token| {
                let [lines, characters, length, kind, modifiers] = *token else {
                    return None;
                };

                character = if lines == 0 {
                    character + characters
                } else {
                    characters
                };

                line += lines;
                let start = position(&json!({ "line": line, "character": character }), &self.text);
                let name = &self.text[start..start + length as usize];

                let mut text = format!(
                    "{}: {name} {}",
                    line + 1,
                    legend["tokenTypes"][kind as usize].as_str()?
                );

                for (index, modifier) in legend["tokenModifiers"].as_array()?.iter().enumerate() {
                    if modifiers & (1 << index) != 0 {
                        text.push(' ');
                        text.push_str(modifier.as_str()?);
                    }
                }

                Some(Value::String(text))
            })
            .collect()
    }

    fn accept(&mut self, items: &[Value], label: &str) -> Result<Value> {
        let item = items
            .iter()
            .find(|item| item["label"] == label)
            .ok_or_else(|| format!("no `{label}` in {}", list(items, items.len())))?;

        let item = self
            .editor
            .request("completionItem/resolve", item.clone())
            .map_err(|error| error.to_string())?;

        let mut edit = item["textEdit"].clone();

        if edit["range"].is_null() {
            edit["range"] = edit["insert"].take();
        }

        let mut edits = item["additionalTextEdits"]
            .as_array()
            .cloned()
            .unwrap_or_default();

        edits.push(edit);

        Ok(json!({
            "detail": item["detail"],
            "documentation": item["documentation"]["value"],
            "from": item["labelDetails"]["description"].as_str().map(portable),
            "text": apply(&self.text, &edits),
        }))
    }

    fn render(&self, value: &Value, uri: &str) -> Value {
        match value {
            Value::Array(items) if items.iter().all(|item| item.get("newText").is_some()) => {
                if items.is_empty() {
                    return json!("nothing to change");
                }

                Value::String(apply(&self.text, items))
            }

            Value::Array(items) => items.iter().map(|item| self.render(item, uri)).collect(),

            Value::Object(fields) => {
                if let Some(changes) = fields.get("changes").and_then(Value::as_object) {
                    let files: BTreeMap<_, _> = changes
                        .iter()
                        .map(|(uri, edits)| {
                            let (name, text) = self.file(uri);
                            let edits = edits.as_array().map_or(&[][..], Vec::as_slice);

                            (name, apply(&text, edits))
                        })
                        .collect();

                    return json!(files);
                }

                if let Some(data) = fields.get("data").and_then(Value::as_array)
                    && fields.contains_key("resultId")
                {
                    return self.tokens(data);
                }

                if fields.len() == 2
                    && let (Some(uri), Some(range)) = (
                        fields.get("uri").and_then(Value::as_str),
                        fields.get("range"),
                    )
                {
                    return Value::String(self.place(uri, range));
                }

                if fields.len() == 2 && fields.contains_key("start") && fields.contains_key("end") {
                    return Value::String(self.place(uri, value));
                }

                let uri = ["uri", "targetUri"]
                    .into_iter()
                    .find_map(|name| fields.get(name)?.as_str())
                    .unwrap_or(uri);

                fields
                    .iter()
                    .map(|(name, value)| {
                        let value = match value.as_str() {
                            Some(title) if name == "title" => json!(portable(title)),
                            _ => self.render(value, uri),
                        };

                        (name.clone(), value)
                    })
                    .collect::<Map<_, _>>()
                    .into()
            }

            Value::String(text) => Value::String(self.shorten(text)),

            _ => value.clone(),
        }
    }
}

fn portable(text: &str) -> String {
    text.replace('\\', "/")
}

fn list(items: &[Value], limit: usize) -> String {
    let mut lines: Vec<_> = items
        .iter()
        .take(limit)
        .map(|item| {
            let label = item["label"].as_str().unwrap_or_default();
            let text = item["textEdit"]["newText"].as_str().unwrap_or_default();
            let detail = item["detail"].as_str().unwrap_or_default();

            let detail = if instar_project::is_source(Path::new(detail)) {
                portable(detail)
            } else {
                detail.to_owned()
            };

            format!("{label} -> {text:?} {detail}")
                .trim_end()
                .to_owned()
        })
        .collect();

    if items.len() > limit {
        lines.push("...".to_owned());
    }

    lines.join("\n")
}

fn print(value: &Value, indentation: usize, output: &mut String) -> Result<()> {
    let margin = "  ".repeat(indentation);

    match value {
        Value::Object(fields) if !fields.is_empty() => {
            for (name, value) in fields {
                write!(output, "\n{margin}{name}:")?;
                print(value, indentation + 1, output)?;
            }
        }

        Value::Array(items) if !items.is_empty() => {
            for item in items {
                write!(output, "\n{margin}-")?;
                print(item, indentation + 1, output)?;
            }
        }

        Value::String(text) if text.contains('\n') => {
            write!(output, " |")?;

            for line in text.split('\n') {
                if line.is_empty() {
                    output.push('\n');
                } else {
                    write!(output, "\n{margin}{line}")?;
                }
            }
        }

        Value::String(text) => write!(output, " {text}")?,
        _ => write!(output, " {value}")?,
    }

    Ok(())
}

fn write(output: &mut String, answer: &Value) -> Result<()> {
    let mut text = String::new();
    print(answer, 0, &mut text)?;
    writeln!(output, "{}", text.trim_start())?;

    Ok(())
}

fn value(table: &Table, name: &str) -> Value {
    table
        .get(name)
        .and_then(|value| serde_json::to_value(value).ok())
        .unwrap_or_default()
}

fn answers(path: &Path) -> Result<()> {
    let directory = path.parent().ok_or("case without a folder")?;
    let case: Table = fs::read_to_string(path)?.parse()?;
    let method = value(&case, "method");
    let method = method.as_str().ok_or("case without a method")?;
    let name = value(&case, "file");
    let name = name.as_str().unwrap_or("input.luau");
    let (text, cursors) = cursors(&fs::read_to_string(directory.join(name))?);

    let mut editor = Editor::start(
        |root| {
            copy(directory, root)?;

            Ok(fs::write(root.join(name), &text)?)
        },
        true,
        &value(&case, "settings"),
        &value(&case, "capabilities"),
    )
    .map_err(|error| error.to_string())?;

    editor.open(name, &text);
    editor.checked(name).map_err(|error| error.to_string())?;

    if let Some(edited) = value(&case, "edited").as_str() {
        editor.change(name, &json!([{ "text": edited }]));
    }

    let mut case = Case {
        text: value(&case, "edited").as_str().unwrap_or(&text).to_owned(),
        name: name.to_owned(),
        editor,
    };

    let mut output = String::new();

    let is_selecting = {
        let table: Table = fs::read_to_string(path)?.parse()?;

        value(&table, "selection") == true
    };

    let positions: Vec<_> = if cursors.is_empty() {
        vec![None]
    } else {
        cursors
            .chunks(if is_selecting { 2 } else { 1 })
            .map(|ends| Some((ends[0], ends[ends.len() - 1])))
            .collect()
    };

    let (accept, limit) = {
        let table: Table = fs::read_to_string(path)?.parse()?;
        let limit = value(&table, "limit").as_u64().unwrap_or(20) as usize;

        (value(&table, "accept"), limit)
    };

    let then = {
        let table: Table = fs::read_to_string(path)?.parse()?;

        value(&table, "then")
    };

    let parameters = {
        let table: Table = fs::read_to_string(path)?.parse()?;

        value(&table, "parameters")
    };

    let moves = {
        let table: Table = fs::read_to_string(path)?.parse()?;

        value(&table, "moves")
    };

    for position in positions {
        let mut parameters = if parameters.is_null() {
            json!({})
        } else {
            parameters.clone()
        };

        parameters["textDocument"] = json!({ "uri": case.editor.uri(name) });

        if let Some(moves) = moves.as_object() {
            let files = moves.iter().map(|(old, new)| {
                json!({
                    "oldUri": case.editor.uri(old),
                    "newUri": case.editor.uri(new.as_str().unwrap_or_default()),
                })
            });

            parameters["files"] = files.collect();
        }

        if let Some(((line, character), (last, end))) = position {
            let position = json!({ "line": line, "character": character });

            writeln!(output, "== {}:{}", line + 1, character + 1)?;

            if method == "textDocument/codeAction" {
                let diagnostics = case.editor.diagnostics.get(&case.editor.path(name));

                parameters["range"] = json!({
                    "start": position,
                    "end": { "line": last, "character": end },
                });

                parameters["context"]["diagnostics"] =
                    diagnostics.map_or_else(|| json!([]), |(_, known)| json!(known));
            }

            parameters["position"] = position;
        }

        match case.editor.request(method, parameters) {
            Ok(answer) if method == "textDocument/completion" => {
                let items = answer["items"].as_array().map_or(&[][..], Vec::as_slice);

                match accept.as_str() {
                    Some(label) => {
                        let accepted = case.accept(items, label)?;
                        write(&mut output, &accepted)?;
                    }

                    None => writeln!(output, "{}", list(items, limit))?,
                }
            }

            Ok(answer) => {
                write(
                    &mut output,
                    &case.render(&answer, &case.editor.uri(&case.name)),
                )?;

                for method in then.as_array().into_iter().flatten() {
                    let method = method.as_str().ok_or("method without a name")?;

                    for item in answer.as_array().into_iter().flatten() {
                        let answer = case
                            .editor
                            .request(method, json!({ "item": item }))
                            .map_err(|error| error.to_string())?;

                        writeln!(output, "-- {method}")?;

                        write(
                            &mut output,
                            &case.render(&answer, &case.editor.uri(&case.name)),
                        )?;
                    }
                }
            }

            Err(error) => writeln!(output, "error: {error}")?,
        }

        for message in case.editor.messages.drain(..) {
            writeln!(output, "message: {}", portable(&message))?;
        }

        output.push('\n');
    }

    case.editor.stop().map_err(|error| error.to_string())?;

    expect(&directory.join("output.txt"), &output)
}

harness! {
    { test = answers, root = "tests/fixtures", pattern = r"case\.toml$" },
}
