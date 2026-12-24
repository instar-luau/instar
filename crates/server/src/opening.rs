use std::path::{Path, PathBuf};

use gen_lsp_types::{
    MessageActionItem, MessageType, ShowDocumentParams, ShowDocumentRequest, ShowMessageRequest,
    ShowMessageRequestParams, Uri,
};

use lsp_server::{RequestId, Response};
use serde_json::Value;

use super::{
    Error, Result, document,
    server::{Server, refusal},
};

pub(crate) fn open(server: &mut Server, id: RequestId) {
    if !server.client.supports("/window/showDocument/support") {
        let error = Error::Invalid("The editor cannot open files for a server.".to_owned());

        server.answer(refusal(id, &error));

        return;
    }

    let mut roots: Vec<_> = server
        .folders
        .iter()
        .filter(|(_, folder)| folder.is_whole)
        .map(|(root, _)| root.clone())
        .collect();

    if roots.len() < 2 {
        show(server, id, roots.pop());

        return;
    }

    let actions = roots.iter().map(|root| MessageActionItem {
        title: root.display().to_string(),
        ..MessageActionItem::default()
    });

    let parameters = ShowMessageRequestParams {
        kind: MessageType::Info,
        message: "Select a folder to open its instar.toml.".to_owned(),
        actions: Some(actions.collect()),
    };

    server.query::<ShowMessageRequest>(parameters, move |server, result| match result {
        Ok(choice) => {
            let root = choice.and_then(|choice| {
                roots
                    .into_iter()
                    .find(|root| root.display().to_string() == choice.title)
            });

            show(server, id, root);
        }

        Err(error) => server.answer(refusal(id, &error)),
    });
}

fn show(server: &mut Server, id: RequestId, root: Option<PathBuf>) {
    let Some(root) = root else {
        server.answer(Response::new_ok(id, Value::Null));

        return;
    };

    match address(&root) {
        Ok(uri) => {
            let parameters = ShowDocumentParams {
                uri,
                external: None,
                take_focus: Some(true),
                selection: None,
            };

            server.query::<ShowDocumentRequest>(parameters, move |server, result| {
                server.answer(match result {
                    Ok(result) => Response::new_ok(id, result.success),
                    Err(error) => refusal(id, &error),
                });
            });
        }

        Err(error) => server.answer(refusal(id, &error)),
    }
}

fn address(root: &Path) -> Result<Uri> {
    document::uri(&root.join("instar.toml"))
}
