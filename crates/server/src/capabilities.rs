use serde_json::{Value, json};

use super::{Client, actions, tokens};

pub(crate) fn capabilities(client: &Client) -> Value {
    let files = json!({ "filters": [{ "scheme": "file", "pattern": { "glob": "**/*" } }] });

    json!({
        "capabilities": {
            "positionEncoding": client.encoding.name(),
            "textDocumentSync": { "openClose": true, "change": 2 },
            "completionProvider": {
                "resolveProvider": true,
                "triggerCharacters": [".", ":", "\"", "'", "`", "/", "@"],
            },
            "hoverProvider": true,
            "signatureHelpProvider": {
                "triggerCharacters": ["(", ","],
                "retriggerCharacters": [")"],
            },
            "inlayHintProvider": { "resolveProvider": true },
            "semanticTokensProvider": tokens::capability(client),
            "definitionProvider": true,
            "typeDefinitionProvider": true,
            "referencesProvider": true,
            "documentHighlightProvider": true,
            "renameProvider": { "prepareProvider": true },
            "callHierarchyProvider": true,
            "typeHierarchyProvider": true,
            "codeActionProvider": { "codeActionKinds": actions::kinds() },
            "executeCommandProvider": { "commands": actions::commands() },
            "documentSymbolProvider": true,
            "workspaceSymbolProvider": true,
            "foldingRangeProvider": true,
            "selectionRangeProvider": true,
            "documentLinkProvider": { "resolveProvider": false },
            "colorProvider": true,
            "documentFormattingProvider": true,
            "documentRangeFormattingProvider": true,
            "documentOnTypeFormattingProvider": { "firstTriggerCharacter": "\n" },
            "workspace": {
                "workspaceFolders": { "supported": true, "changeNotifications": true },
                "fileOperations": {
                    "didCreate": files,
                    "willRename": files,
                    "didRename": files,
                    "didDelete": files,
                },
            },
        },
        "serverInfo": { "name": "instar", "version": env!("CARGO_PKG_VERSION") },
    })
}
