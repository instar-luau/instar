use std::{
    collections::HashMap,
    error::Error,
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crossbeam_channel::RecvTimeoutError;
use gen_lsp_types::Uri;
use instar_server::{Failure, serve};
use lsp_server::{Connection, Message, Notification, Request, RequestId, Response};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::library::library;

type Result<Value = ()> = std::result::Result<Value, Box<dyn Error>>;

const PATIENCE: Duration = Duration::from_secs(30);

pub(crate) struct Editor {
    pub(crate) root: PathBuf,

    pub(crate) capabilities: Value,

    pub(crate) settings: Value,

    pub(crate) diagnostics: HashMap<PathBuf, (Option<i64>, Vec<Value>)>,

    pub(crate) messages: Vec<String>,

    pub(crate) edits: Vec<Value>,

    pub(crate) opened: Vec<String>,

    connection: Connection,
    pub(crate) server: Option<JoinHandle<std::result::Result<(), Failure>>>,
    pub(crate) versions: HashMap<PathBuf, i64>,
    requests: i32,
    _folder: TempDir,
    cache: TempDir,
}

impl Editor {
    pub(crate) fn start(
        prepare: impl FnOnce(&Path) -> Result,
        has_folder: bool,
        options: &Value,
        capabilities: &Value,
    ) -> Result<Self> {
        let folder = TempDir::new()?;
        let cache = TempDir::new()?;
        let root = folder.path().canonicalize()?;

        prepare(&root)?;

        let library = library(cache.path())?;
        let (connection, other) = Connection::memory();
        let server = thread::spawn(move || serve(&other, library));

        let mut editor = Self {
            capabilities: Value::Null,
            settings: Value::Null,
            diagnostics: HashMap::new(),
            messages: Vec::new(),
            edits: Vec::new(),
            opened: Vec::new(),
            connection,
            server: Some(server),
            versions: HashMap::new(),
            requests: 0,
            _folder: folder,
            cache,
            root,
        };

        let folders = if has_folder {
            json!([{ "uri": editor.uri(""), "name": "test" }])
        } else {
            Value::Null
        };

        let answer = editor.request(
            "initialize",
            json!({
                "processId": null,
                "rootUri": null,
                "capabilities": capabilities,
                "initializationOptions": options,
                "workspaceFolders": folders,
            }),
        )?;

        editor.capabilities = answer["capabilities"].clone();
        editor.notify("initialized", json!({}));

        Ok(editor)
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        if let Some(name) = name.strip_prefix("CACHE") {
            self.cache.path().join(name.trim_start_matches('/'))
        } else if name.is_empty() {
            self.root.clone()
        } else {
            self.root.join(name)
        }
    }

    pub(crate) fn uri(&self, name: &str) -> String {
        Uri::from_file_path(self.path(name)).map_or_default(|uri| uri.to_string())
    }

    pub(crate) fn notify(&self, method: &str, parameters: Value) {
        drop(
            self.connection
                .sender
                .send(Notification::new(method.to_owned(), parameters).into()),
        );
    }

    pub(crate) fn ask(&mut self, method: &str, parameters: Value) -> RequestId {
        self.requests += 1;

        let id = RequestId::from(self.requests);

        drop(
            self.connection
                .sender
                .send(Request::new(id.clone(), method.to_owned(), parameters).into()),
        );

        id
    }

    pub(crate) fn request(&mut self, method: &str, parameters: Value) -> Result<Value> {
        let id = self.ask(method, parameters);
        let response = self.answer(&id)?;

        match response.error {
            Some(error) => Err(error.message.into()),
            None => Ok(response.result.unwrap_or_default()),
        }
    }

    pub(crate) fn answer(&mut self, id: &RequestId) -> Result<Response> {
        let deadline = Instant::now() + PATIENCE;

        loop {
            if let Some(response) = self.receive(deadline)?
                && response.id == *id
            {
                return Ok(response);
            }
        }
    }

    fn receive(&mut self, deadline: Instant) -> Result<Option<Response>> {
        match self.connection.receiver.recv_deadline(deadline)? {
            Message::Response(response) => return Ok(Some(response)),

            Message::Request(request) => {
                let result = match request.method.as_str() {
                    "workspace/configuration" => {
                        let items = request.params["items"].as_array().map_or(0, Vec::len);

                        Value::Array(vec![self.settings.clone(); items])
                    }

                    "workspace/applyEdit" => {
                        self.edits.push(request.params["edit"].clone());

                        json!({ "applied": true })
                    }

                    "window/showMessageRequest" => request.params["actions"][1].clone(),

                    "window/showDocument" => {
                        let uri = request.params["uri"].as_str().unwrap_or_default();

                        self.opened.push(uri.to_owned());

                        json!({ "success": true })
                    }

                    _ => Value::Null,
                };

                self.connection
                    .sender
                    .send(Response::new_ok(request.id, result).into())?;
            }

            Message::Notification(notification) => {
                let parameters = notification.params;

                match notification.method.as_str() {
                    "textDocument/publishDiagnostics" => {
                        let uri: Uri = parameters["uri"].as_str().ok_or("no address")?.parse()?;
                        let path = uri.to_file_path().map_err(|()| "not a file")?;

                        let diagnostics = parameters["diagnostics"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default();

                        self.diagnostics
                            .insert(path, (parameters["version"].as_i64(), diagnostics));
                    }

                    "window/showMessage" => {
                        let message = parameters["message"].as_str().unwrap_or_default();

                        self.messages.push(message.to_owned());
                    }

                    _ => {}
                }
            }
        }

        Ok(None)
    }

    pub(crate) fn wait(&mut self, is_done: impl Fn(&Self) -> bool) -> Result {
        let deadline = Instant::now() + PATIENCE;

        while !is_done(self) {
            self.receive(deadline)
                .map_err(|error| format!("{error}: {:?} {:?}", self.diagnostics, self.messages))?;
        }

        Ok(())
    }

    pub(crate) fn settle(&mut self, moment: Duration) -> Result {
        loop {
            match self.receive(Instant::now() + moment) {
                Ok(_) => {}

                Err(error)
                    if error.downcast_ref::<RecvTimeoutError>()
                        == Some(&RecvTimeoutError::Timeout) =>
                {
                    return Ok(());
                }

                Err(error) => return Err(error),
            }
        }
    }

    pub(crate) fn open(&mut self, name: &str, text: &str) {
        self.versions.insert(self.path(name), 1);

        self.notify(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": self.uri(name),
                    "languageId": "luau",
                    "version": 1,
                    "text": text,
                },
            }),
        );
    }

    pub(crate) fn change(&mut self, name: &str, changes: &Value) {
        let path = self.path(name);
        let uri = self.uri(name);
        let version = self.versions.entry(path).or_default();

        *version += 1;

        let parameters = json!({
            "textDocument": { "uri": uri, "version": *version },
            "contentChanges": changes,
        });

        self.notify("textDocument/didChange", parameters);
    }

    pub(crate) fn mistakes(&self, name: &str) -> Vec<String> {
        self.diagnostics
            .get(&self.path(name))
            .into_iter()
            .flat_map(|(_, diagnostics)| diagnostics)
            .map(|diagnostic| {
                format!(
                    "{}: {}",
                    diagnostic["range"]["start"]["line"],
                    diagnostic["message"].as_str().unwrap_or_default(),
                )
            })
            .collect()
    }

    pub(crate) fn checked(&mut self, name: &str) -> Result<Vec<String>> {
        let path = self.path(name);
        let version = self.versions.get(&path).copied();

        self.wait(|editor| {
            editor
                .diagnostics
                .get(&path)
                .is_some_and(|(known, _)| *known == version)
        })?;

        self.settle(Duration::from_millis(100))?;

        Ok(self.mistakes(name))
    }

    pub(crate) fn stop(mut self) -> Result {
        self.request("shutdown", Value::Null)?;
        self.notify("exit", Value::Null);

        let server = self.server.take().ok_or("no server")?;

        Ok(server.join().map_err(|_panic| "the server panicked")??)
    }
}
