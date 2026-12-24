use std::sync::Arc;

use gen_lsp_types::{
    CancelNotification, CancelParams, ConfigurationItem, ConfigurationParams, ConfigurationRequest,
    DidChangeConfigurationNotification, DidChangeTextDocumentNotification,
    DidChangeWatchedFilesNotification, DidChangeWorkspaceFoldersNotification,
    DidCloseTextDocumentNotification, DidCreateFilesNotification, DidDeleteFilesNotification,
    DidOpenTextDocumentNotification, DidRenameFilesNotification, Id, Notification as Kind, Uri,
    WorkDoneProgressCancelNotification,
};

use instar_syntax::File;
use lsp_server::{Notification, RequestId};
use serde_json::Value;

use super::{Document, Result, document, server::Server, settings::Settings};

fn read<Message: Kind>(notification: &mut Notification) -> Result<Option<Message::Params>> {
    if notification.method != Message::METHOD.to_string() {
        return Ok(None);
    }

    Ok(Some(serde_json::from_value(notification.params.take())?))
}

pub(crate) fn receive(server: &mut Server, mut notification: Notification) -> Result<()> {
    let notification = &mut notification;

    if let Some(parameters) = read::<DidChangeTextDocumentNotification>(notification)? {
        let encoding = server.client.encoding;
        let identifier = parameters.text_document;

        return server.edit(
            &identifier.text_document_identifier.uri,
            identifier.version,
            |file| {
                File::new(document::change(
                    file.text(),
                    parameters.content_changes,
                    encoding,
                ))
            },
        );
    }

    if let Some(CancelParams { id }) = read::<CancelNotification>(notification)? {
        server.cancel(&match id {
            Id::Int(id) => RequestId::from(id),
            Id::String(id) => RequestId::from(id),
        });
    } else if let Some(parameters) = read::<DidOpenTextDocumentNotification>(notification)? {
        let item = parameters.text_document;

        let Ok(path) = document::path(&item.uri) else {
            return Ok(());
        };

        server.open(
            &path,
            Document {
                uri: item.uri,
                version: item.version,
            },
            File::new(item.text),
        )?;
    } else if let Some(parameters) = read::<DidCloseTextDocumentNotification>(notification)? {
        if document::path(&parameters.text_document.uri).is_ok() {
            server.close(&parameters.text_document.uri)?;
        }
    } else if let Some(parameters) = read::<DidChangeWatchedFilesNotification>(notification)? {
        server.touch(parameters.changes.iter().map(|change| &change.uri));
    } else if let Some(parameters) = read::<DidCreateFilesNotification>(notification)? {
        server.touch(parameters.files.iter().map(|file| &file.uri));
    } else if let Some(parameters) = read::<DidDeleteFilesNotification>(notification)? {
        server.touch(parameters.files.iter().map(|file| &file.uri));
    } else if let Some(parameters) = read::<DidRenameFilesNotification>(notification)? {
        let files = parameters.files.iter();

        server.touch(files.flat_map(|file| [&file.old_uri, &file.new_uri]));
    } else if let Some(parameters) = read::<DidChangeWorkspaceFoldersNotification>(notification)? {
        for folder in parameters.event.removed {
            server.remove(&folder.uri);
        }

        for folder in parameters.event.added {
            server.add(&folder.uri);
        }

        server.request_settings();
    } else if let Some(parameters) = read::<WorkDoneProgressCancelNotification>(notification)? {
        for folder in server.folders.values() {
            folder.stop(&parameters.token);
        }
    } else if let Some(parameters) = read::<DidChangeConfigurationNotification>(notification)? {
        server.configure(parameters.settings);
        server.request_settings();
    }

    Ok(())
}

impl Server {
    fn touch<'uri>(&mut self, uris: impl IntoIterator<Item = &'uri Uri>) {
        for uri in uris {
            if let Ok(path) = document::path(uri)
                && let Some((path, root)) = self.owner(&path)
            {
                self.changed(&root, [path]);
            }
        }
    }

    pub(crate) fn configure(&mut self, value: Value) {
        let (settings, errors) = Settings::read(value);

        for error in &errors {
            self.client.fail(error);
        }

        if let Some(settings) = settings
            && settings != *self.settings
        {
            self.settings = Arc::new(settings);

            let roots: Vec<_> = self
                .folders
                .iter()
                .filter(|(_, folder)| folder.settings.is_none())
                .map(|(root, _)| root.clone())
                .collect();

            for root in roots {
                self.check(&root);
            }
        }
    }

    pub(crate) fn request_settings(&mut self) {
        if !self.client.supports("/workspace/configuration") {
            return;
        }

        let mut roots: Vec<_> = self
            .folders
            .iter()
            .filter(|(_, folder)| folder.is_whole)
            .filter_map(|(root, _)| Some((Some(root.clone()), Some(document::uri(root).ok()?))))
            .collect();

        if roots.is_empty() {
            roots.push((None, None));
        }

        let items = roots
            .iter()
            .map(|(_, uri)| ConfigurationItem {
                scope_uri: uri.clone(),
                section: Some("instar".to_owned()),
            })
            .collect();

        self.query::<ConfigurationRequest>(ConfigurationParams { items }, move |server, values| {
            let values = match values {
                Ok(values) => values,

                Err(error) => {
                    server.client.fail(&error);

                    return;
                }
            };

            for ((root, _), value) in roots.into_iter().zip(values) {
                let Some(root) = root else {
                    server.configure(value);

                    continue;
                };

                let (settings, errors) = Settings::read(value);
                let settings = settings.map(Arc::new);

                for error in &errors {
                    server.client.fail(error);
                }

                if let Some(folder) = server.folders.get_mut(&root)
                    && folder.settings != settings
                {
                    folder.settings = settings;
                    server.check(&root);
                }
            }
        });
    }
}
