//! Language server responses for fixture documents with a `$` cursor.

use std::{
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
    fn start(root: &Path) -> Result<Self> {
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
                "workspaceFolders": [{ "uri": uri, "name": "fixture" }],
                "capabilities": {
                    "workspace": { "configuration": true, "workspaceFolders": true },
                    "textDocument": {
                        "completion": { "completionItem": { "labelDetailsSupport": true } },
                        "hover": { "contentFormat": ["markdown"] },
                        "rename": { "prepareSupport": true },
                    },
                },
            }),
        )?;

        server.notify("initialized", &json!({}))?;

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

    fn request(&mut self, method: &str, params: &Value) -> Result<Value> {
        self.next += 1;
        let id = self.next;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;

        loop {
            let message = self.messages.recv_timeout(TIMEOUT)?;

            match (message.get("id"), message.get("method")) {
                (Some(_), Some(method)) => {
                    let result = if method == "workspace/configuration" {
                        let count = message["params"]["items"].as_array().map_or(0, Vec::len);

                        Value::Array(vec![json!({}); count])
                    } else {
                        Value::Null
                    };

                    let response =
                        json!({ "jsonrpc": "2.0", "id": message["id"], "result": result });

                    self.send(&response)?;
                }

                (Some(found), None) if *found == json!(id) => {
                    if let Some(error) = message.get("error") {
                        return Ok(json!({ "error": error["message"] }));
                    }

                    return Ok(message["result"].clone());
                }

                _ => {}
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.child.kill());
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

        "textDocument/onTypeFormatting" => {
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

    let uri = uri(&path)?;
    let mut server = Server::start(directory.path())?;

    server.notify(
        "textDocument/didOpen",
        &json!({ "textDocument": { "uri": uri, "languageId": "luau", "version": 1, "text": text } }),
    )?;

    let position = position(&text, cursor);

    let mut params = Map::from_iter([
        ("textDocument".to_owned(), json!({ "uri": uri })),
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

    if method == "textDocument/foldingRange" {
        params.remove("position");
    }

    if let Some(extra) = request["params"].as_object() {
        params.extend(extra.clone());
    }

    let params = Value::Object(params);
    let mut response = server.request(method, &params)?;

    if request["incomplete"] == true {
        let mut params = params;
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

    let actual = render(method, &response, &text, &uri, &request);
    assert_eq!(actual, expected, "{}", input.display());

    Ok(())
}

harness! {
    { test = fixtures, root = "tests/fixtures/server", pattern = r"(^|/)input\.luau$" },
}
