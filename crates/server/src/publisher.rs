use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
};

use gen_lsp_types::{Diagnostic, PublishDiagnosticsNotification, PublishDiagnosticsParams};

use super::{Client, Document, document};

pub(crate) type Diagnostics = BTreeMap<PathBuf, Vec<Diagnostic>>;

pub(crate) struct Report {
    pub(crate) diagnostics: Diagnostics,

    pub(crate) documents: Arc<HashMap<PathBuf, Document>>,

    pub(crate) is_final: bool,
}

#[derive(Default)]
pub(crate) struct Publisher {
    shown: BTreeMap<PathBuf, (Option<i32>, Vec<Diagnostic>)>,
}

impl Publisher {
    pub(crate) fn publish(
        &mut self,
        client: &Client,
        report: Report,
        is_owned: impl Fn(&Path) -> bool,
    ) {
        let Report {
            mut diagnostics,
            documents,
            is_final,
        } = report;

        for path in documents.keys().chain(self.shown.keys()) {
            if !diagnostics.contains_key(path) {
                diagnostics.insert(path.clone(), Vec::new());
            }
        }

        for (path, diagnostics) in diagnostics {
            if is_owned(&path) {
                self.show(client, path, diagnostics, &documents, is_final);
            }
        }
    }

    pub(crate) fn retain(&mut self, client: &Client, is_owned: impl Fn(&Path) -> bool) {
        let paths: Vec<_> = self
            .shown
            .keys()
            .filter(|path| !is_owned(path))
            .cloned()
            .collect();

        for path in paths {
            self.show(client, path, Vec::new(), &HashMap::new(), false);
        }
    }

    fn show(
        &mut self,
        client: &Client,
        path: PathBuf,
        diagnostics: Vec<Diagnostic>,
        documents: &HashMap<PathBuf, Document>,
        is_final: bool,
    ) {
        let document = documents.get(&path);
        let version = document.map(|document| document.version);
        let is_awaited = is_final && document.is_some();

        let is_same = match self.shown.get(&path) {
            Some((known, shown)) => *shown == diagnostics && !(is_awaited && *known != version),
            None => diagnostics.is_empty() && !is_awaited,
        };

        if is_same {
            return;
        }

        let uri = match document {
            Some(document) => document.uri.clone(),

            None => match document::uri(&path) {
                Ok(uri) => uri,
                Err(_) => return,
            },
        };

        if diagnostics.is_empty() && document.is_none() {
            self.shown.remove(&path);
        } else {
            self.shown
                .insert(path, (version.filter(|_| is_final), diagnostics.clone()));
        }

        client.notify::<PublishDiagnosticsNotification>(PublishDiagnosticsParams {
            uri,
            version,
            diagnostics,
        });
    }
}
