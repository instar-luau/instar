//! Language server responses for fixture documents with a `$` cursor.

use std::{
    fmt::Write as _,
    fs,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

use datatest_stable::{Result, harness};
use serde_json::{Map, Value, json};

const EXECUTABLE: &str = env!("CARGO_BIN_EXE_instar");
const MARKER: char = '$';
const TIMEOUT: Duration = Duration::from_secs(60);
const RETRIES: usize = 200;

struct Server {
    child: Child,
    input: ChildStdin,
    messages: Receiver<Value>,
    next: u64,
}

impl Server {
    fn start(root: &Path, options: &Value, watches_files: bool) -> Result<Self> {
        let mut child = Command::new(EXECUTABLE)
            .arg("server")
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;

        let input = child.stdin.take().ok_or("server stdin")?;
        let output = child.stdout.take().ok_or("server stdout")?;
        let (sender, messages) = mpsc::channel();

        thread::spawn(move || {
            let mut reader = BufReader::new(output);

            loop {
                let mut length = 0;

                loop {
                    let mut line = String::new();

                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }

                    let line = line.trim();

                    if line.is_empty() {
                        break;
                    }

                    if let Some(value) = line.strip_prefix("Content-Length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }

                let mut body = vec![0; length];

                if reader.read_exact(&mut body).is_err() {
                    return;
                }

                let Ok(message) = serde_json::from_slice::<Value>(&body) else {
                    return;
                };

                if sender.send(message).is_err() {
                    return;
                }
            }
        });

        let mut server = Self {
            child,
            input,
            messages,
            next: 0,
        };

        let uri = uri(root)?;

        server.request(
            "initialize",
            &json!({
                "processId": null,
                "rootUri": uri,
                "initializationOptions": options,
                "workspaceFolders": [{ "uri": uri, "name": "fixture" }],
                "capabilities": {
                    "workspace": {
                        "configuration": true,
                        "workspaceFolders": true,
                        "didChangeWatchedFiles": { "dynamicRegistration": watches_files }
                    },
                    "textDocument": {
                        "completion": { "completionItem": { "labelDetailsSupport": true } },
                        "hover": { "contentFormat": ["markdown"] },
                        "semanticTokens": {
                            "requests": {"full": true}, "formats": ["relative"],
                            "tokenTypes": ["variable", "parameter", "function"],
                            "tokenModifiers": ["declaration", "readonly", "modification"]
                        },
                        "rename": { "prepareSupport": true },
                    },
                },
            }),
        )?;

        server.notify("initialized", &json!({}))?;

        if watches_files {
            loop {
                let message = server.receive()?;

                if message["method"] == "client/registerCapability"
                    && message["params"]["registrations"]
                        .as_array()
                        .is_some_and(|entries| {
                            entries
                                .iter()
                                .any(|entry| entry["method"] == "workspace/didChangeWatchedFiles")
                        })
                {
                    break;
                }
            }
        }

        Ok(server)
    }

    fn send(&mut self, message: &Value) -> Result<()> {
        let body = serde_json::to_vec(message)?;
        write!(self.input, "Content-Length: {}\r\n\r\n", body.len())?;
        self.input.write_all(&body)?;
        self.input.flush()?;

        Ok(())
    }

    fn notify(&mut self, method: &str, params: &Value) -> Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }))
    }

    fn receive(&mut self) -> Result<Value> {
        let message = self.messages.recv_timeout(TIMEOUT)?;

        if let (Some(id), Some(method)) = (message.get("id"), message.get("method")) {
            let result = if method == "workspace/configuration" {
                let count = message["params"]["items"].as_array().map_or(0, Vec::len);

                Value::Array(vec![json!({}); count])
            } else {
                Value::Null
            };

            self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))?;
        }

        Ok(message)
    }

    fn request(&mut self, method: &str, params: &Value) -> Result<Value> {
        self.next += 1;
        let id = self.next;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;

        loop {
            let mut message = self.receive()?;

            if message.get("method").is_none() && message["id"] == id {
                if let Some(error) = message.get("error") {
                    return Ok(json!({ "error": error["message"] }));
                }

                return Ok(message["result"].take());
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.child.kill());
        drop(self.child.wait());
    }
}

fn uri(path: &Path) -> Result<String> {
    let path = path.canonicalize()?;
    let text = path.to_str().ok_or("non-UTF-8 path")?;

    let text = text
        .strip_prefix(r"\\?\")
        .unwrap_or(text)
        .replace('\\', "/");

    Ok(if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    })
}

fn position(text: &str, offset: usize) -> Value {
    let before = &text[..offset];
    let line = before.matches('\n').count();
    let start = before.rfind('\n').map_or(0, |index| index + 1);

    json!({ "line": line, "character": before[start..].encode_utf16().count() })
}

fn offset(text: &str, position: &Value) -> usize {
    let line = usize::try_from(position["line"].as_u64().unwrap_or(0)).unwrap_or(0);
    let character = usize::try_from(position["character"].as_u64().unwrap_or(0)).unwrap_or(0);

    let start = match line.checked_sub(1) {
        Some(previous) => text
            .match_indices('\n')
            .nth(previous)
            .map_or(text.len(), |(index, _)| index + 1),

        None => 0,
    };

    let mut units = 0;

    for (index, character_value) in text[start..].char_indices() {
        if units >= character || character_value == '\n' {
            return start + index;
        }

        units += character_value.len_utf16();
    }

    text.len()
}

fn apply(text: &str, edits: &[Value]) -> String {
    let mut edits: Vec<_> = edits
        .iter()
        .map(|edit| {
            let range = edit
                .get("range")
                .or_else(|| edit.get("replace"))
                .unwrap_or(&Value::Null);

            (
                offset(text, &range["start"]),
                offset(text, &range["end"]),
                edit["newText"].as_str().unwrap_or_default(),
            )
        })
        .collect();

    edits.sort_by_key(|(start, end, _)| (*start, *end));
    let mut result = text.to_owned();

    for (start, end, replacement) in edits.into_iter().rev() {
        result.replace_range(start..end, replacement);
    }

    result
}

fn changes(edit: &Value, uri: &str) -> Vec<Value> {
    if let Some(edits) = edit["changes"][uri].as_array() {
        return edits.clone();
    }

    edit["documentChanges"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|change| change["textDocument"]["uri"] == uri)
        .flat_map(|change| change["edits"].as_array().cloned().unwrap_or_default())
        .collect()
}

fn render(method: &str, response: &Value, text: &str, uri: &str, request: &Value) -> String {
    if let Some(error) = response.get("error") {
        return format!("error: {}\n", error.as_str().unwrap_or_default());
    }

    match method {
        "textDocument/hover" => format!(
            "{}\n",
            response["contents"]["value"].as_str().unwrap_or("null")
        ),

        "textDocument/rename" => apply(text, &changes(response, uri)),

        "textDocument/semanticTokens/full" => format!("{}\n", response["data"]),

        "textDocument/inlayHint" => {
            let mut output = String::new();

            for hint in response.as_array().into_iter().flatten() {
                writeln!(
                    output,
                    "{}:{} {}",
                    hint["position"]["line"],
                    hint["position"]["character"],
                    hint["label"].as_str().unwrap_or_default()
                )
                .expect("write hint");
            }

            output
        }

        "callHierarchy/incomingCalls"
        | "callHierarchy/outgoingCalls"
        | "typeHierarchy/supertypes"
        | "typeHierarchy/subtypes" => {
            let mut output = String::new();

            for item in response.as_array().into_iter().flatten() {
                let symbol = item.get("from").or_else(|| item.get("to")).unwrap_or(item);

                writeln!(
                    output,
                    "{}:{}",
                    symbol["name"].as_str().unwrap_or_default(),
                    symbol["selectionRange"]["start"]["line"]
                )
                .expect("write hierarchy item");
            }

            output
        }

        "textDocument/formatting" | "textDocument/onTypeFormatting" => {
            apply(text, response.as_array().map_or(&[], Vec::as_slice))
        }

        "textDocument/completion" => {
            let mut items = response["items"]
                .as_array()
                .or_else(|| response.as_array())
                .cloned()
                .unwrap_or_default();

            items.sort_by(|left, right| {
                let key = |item: &Value| {
                    item["sortText"]
                        .as_str()
                        .or_else(|| item["label"].as_str())
                        .unwrap_or_default()
                        .to_owned()
                };

                key(left).cmp(&key(right))
            });

            if let Some(label) = request["label"].as_str() {
                return items
                    .iter()
                    .find(|item| item["label"] == label)
                    .map_or_else(
                        || format!("missing: {label}\n"),
                        |item| {
                            let mut edits = vec![item["textEdit"].clone()];

                            edits.extend(
                                item["additionalTextEdits"]
                                    .as_array()
                                    .cloned()
                                    .unwrap_or_default(),
                            );

                            apply(text, &edits)
                        },
                    );
            }

            let limit = usize::try_from(request["limit"].as_u64().unwrap_or(10)).unwrap_or(10);

            items
                .iter()
                .take(limit)
                .map(|item| {
                    let inserted = item["textEdit"]["newText"]
                        .as_str()
                        .or_else(|| item["insertText"].as_str())
                        .or_else(|| item["label"].as_str())
                        .unwrap_or_default();

                    format!(
                        "{} -> {inserted}\n",
                        item["label"].as_str().unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .concat()
        }

        "textDocument/codeAction" => response
            .as_array()
            .into_iter()
            .flatten()
            .map(|action| {
                let marker = if action["isPreferred"] == true {
                    "* "
                } else {
                    ""
                };

                let title = action["title"].as_str().unwrap_or_default();

                format!(
                    "{marker}{title}\n{}---\n",
                    apply(text, &changes(&action["edit"], uri))
                )
            })
            .collect::<Vec<_>>()
            .concat(),

        "textDocument/definition" | "textDocument/references" => response
            .as_array()
            .into_iter()
            .flatten()
            .map(|location| {
                let start = &location["range"]["start"];

                let file = location["uri"]
                    .as_str()
                    .unwrap_or_default()
                    .rsplit('/')
                    .next()
                    .unwrap_or_default();

                format!(
                    "{file}:{}:{}\n",
                    start["line"].as_u64().unwrap_or(0) + 1,
                    start["character"].as_u64().unwrap_or(0) + 1
                )
            })
            .collect::<Vec<_>>()
            .concat(),

        "textDocument/foldingRange" => response
            .as_array()
            .into_iter()
            .flatten()
            .map(|range| {
                format!(
                    "{}-{} {}\n",
                    range["startLine"].as_u64().unwrap_or(0) + 1,
                    range["endLine"].as_u64().unwrap_or(0) + 1,
                    range["kind"].as_str().unwrap_or("none")
                )
            })
            .collect::<Vec<_>>()
            .concat(),

        _ => format!("{response:#}\n"),
    }
}

fn copy(source: &Path, destination: &Path) -> Result<()> {
    for entry in fs::read_dir(source)? {
        let path = entry?.path();
        let target = destination.join(path.file_name().ok_or("file name")?);

        if path.is_dir() {
            fs::create_dir_all(&target)?;
            copy(&path, &target)?;
        } else {
            fs::copy(&path, target)?;
        }
    }

    Ok(())
}

fn fixtures(input: &Path) -> Result<()> {
    let fixture = input.parent().ok_or("fixture directory")?;
    let request: Value = serde_json::from_str(&fs::read_to_string(fixture.join("request.json"))?)?;
    let method = request["method"].as_str().ok_or("request method")?;
    let expected = fs::read_to_string(fixture.join("expected.txt"))?;

    let directory = tempfile::tempdir()?;
    copy(fixture, directory.path())?;

    let marked = fs::read_to_string(input)?;
    let cursor = marked.find(MARKER).ok_or("cursor marker")?;
    let text = marked.replacen(MARKER, "", 1);
    let path = directory.path().join("input.luau");
    fs::write(&path, &text)?;

    let address = uri(&path)?;
    let changes = request["changes"].as_array();

    let mut server = Server::start(
        directory.path(),
        &request["initializationOptions"],
        changes.is_some(),
    )?;

    server.notify(
        "textDocument/didOpen",
        &json!({ "textDocument": { "uri": address, "languageId": "luau", "version": 1, "text": text } }),
    )?;

    let position = position(&text, cursor);

    let mut params = Map::from_iter([
        ("textDocument".to_owned(), json!({ "uri": address })),
        ("position".to_owned(), position.clone()),
    ]);

    if method == "textDocument/codeAction" {
        params.remove("position");

        params.insert(
            "range".to_owned(),
            json!({ "start": position, "end": position }),
        );

        params.insert("context".to_owned(), json!({ "diagnostics": [] }));
    }

    if matches!(
        method,
        "textDocument/foldingRange"
            | "textDocument/semanticTokens/full"
            | "textDocument/inlayHint"
            | "textDocument/formatting"
    ) {
        params.remove("position");
    }

    if method == "textDocument/inlayHint" {
        params.insert(
            "range".to_owned(),
            json!({ "start": {"line": 0, "character": 0}, "end": position }),
        );
    }

    if let Some(extra) = request["params"].as_object() {
        params.extend(extra.clone());
    }

    let params = Value::Object(params);
    let mut response = server.request(method, &params)?;

    if request["incomplete"] == true {
        let mut params = params.clone();
        params["context"] = json!({ "triggerKind": 3 });
        response = server.request(method, &params)?;

        for _ in 0..RETRIES {
            let Some(label) = request["label"].as_str() else {
                break;
            };

            if response["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item["label"] == label))
            {
                break;
            }

            thread::sleep(Duration::from_millis(50));
            response = server.request(method, &params)?;
        }
    }

    let mut actual = String::new();

    if let Some(queries) = request["queries"].as_array() {
        let item = response
            .get(0)
            .ok_or_else(|| format!("Expected a hierarchy item: {response}"))?;

        for query in queries {
            let query = query.as_str().ok_or("hierarchy method")?;
            let result = server.request(query, &json!({ "item": item }))?;
            actual.push_str(&render(query, &result, &text, &address, &request));
        }
    } else {
        actual = render(method, &response, &text, &address, &request);
    }

    for change in changes.into_iter().flatten() {
        let file = directory
            .path()
            .join(change["file"].as_str().ok_or("changed file")?);

        let location = uri(&file)?;

        let kind = if let Some(contents) = change["contents"].as_str() {
            fs::write(&file, contents)?;

            2
        } else {
            fs::remove_file(&file)?;

            3
        };

        server.notify(
            "workspace/didChangeWatchedFiles",
            &json!({"changes": [{"uri": location, "type": kind}]}),
        )?;

        let result = server.request(method, &params)?;
        actual.push_str(&render(method, &result, &text, &address, &request));
    }

    assert_eq!(actual, expected, "{}", input.display());

    Ok(())
}

fn settings(path: &Path) -> Result<()> {
    let manifest: Value = serde_json::from_str(&fs::read_to_string(path)?)?;

    let properties = manifest["contributes"]["configuration"]["properties"]
        .as_object()
        .ok_or("settings")?;

    let directory = tempfile::tempdir()?;
    let mut index = 0_usize;

    loop {
        let mut settings = json!({});
        let mut has_variant = false;

        for (key, property) in properties {
            if property["scope"] == "machine" {
                continue;
            }

            let mut value = &mut settings;

            for field in key
                .strip_prefix("instar.")
                .ok_or("setting prefix")?
                .split('.')
            {
                value = &mut value[field];
            }

            *value = if let Some(variant) = index
                .checked_sub(1)
                .and_then(|option| property["enum"].get(option))
            {
                has_variant = true;

                variant.clone()
            } else {
                property["default"].clone()
            };
        }

        if index > 0 && !has_variant {
            break;
        }

        let mut server = Server::start(directory.path(), &settings, false)?;

        loop {
            let message = server.messages.recv_timeout(TIMEOUT)?;

            if message["method"] == "workspace/configuration" {
                break;
            }

            if message.get("id").is_some() {
                server.send(&json!({"jsonrpc":"2.0", "id":message["id"], "result": null}))?;
            }

            if message["method"] == "window/showMessage" && message["params"]["type"] == 1 {
                return Err(format!("Rejected VS Code settings {settings}: {message}").into());
            }
        }

        index += 1;
    }

    Ok(())
}

harness! {
    { test = settings, root = "../../editors/vscode", pattern = r"^package\.json$" },
    { test = fixtures, root = "tests/fixtures/server", pattern = r"(^|/)input\.luau$" },
}
