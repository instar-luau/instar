use gen_lsp_types::{
    CallHierarchyIncomingCallsRequest, CallHierarchyOutgoingCallsRequest,
    CallHierarchyPrepareRequest, CodeActionRequest, ColorPresentationRequest, CompletionRequest,
    CompletionResolveRequest, DefinitionRequest, DocumentColorRequest, DocumentFormattingRequest,
    DocumentHighlightRequest, DocumentLinkRequest, DocumentOnTypeFormattingRequest,
    DocumentRangeFormattingRequest, DocumentSymbolRequest, ExecuteCommandParams,
    FoldingRangeRequest, HoverRequest, InlayHintRequest, InlayHintResolveRequest,
    PrepareRenameRequest, ReferencesRequest, RenameRequest, Request, SelectionRangeRequest,
    SemanticTokensDeltaRequest, SemanticTokensRangeRequest, SemanticTokensRequest,
    SignatureHelpRequest, TypeDefinitionRequest, TypeHierarchyPrepareRequest,
    TypeHierarchySubtypesRequest, TypeHierarchySupertypesRequest, WillRenameFilesRequest,
    WorkspaceSymbolRequest,
};

use serde::Deserialize as _;
use serde_json::Value;

use super::{
    Result, Snapshot, actions, calls, classes, colors, completion, files, folding, hints, hover,
    layout, links, navigation, renaming, selection, signatures, symbols, tokens,
};

type Answer = dyn FnOnce(&Snapshot, &Value) -> Result<Value> + Send;

pub(crate) struct Route {
    pub(crate) needs_types: bool,

    pub(crate) answer: Box<Answer>,
}

fn route<Kind: Request>(
    needs_types: bool,
    answer: fn(&Snapshot, &Kind::Params) -> Result<Kind::Result>,
) -> Route {
    Route {
        needs_types,
        answer: Box::new(move |snapshot, parameters| {
            let result = answer(snapshot, &Kind::Params::deserialize(parameters)?)?;

            Ok(serde_json::to_value(result)?)
        }),
    }
}

pub(crate) fn find(method: &str) -> Option<Route> {
    Some(match method {
        "textDocument/hover" => route::<HoverRequest>(true, hover::hover),
        "textDocument/completion" => route::<CompletionRequest>(true, completion::complete),
        "completionItem/resolve" => route::<CompletionResolveRequest>(true, completion::resolve),
        "textDocument/formatting" => route::<DocumentFormattingRequest>(false, layout::file),

        "textDocument/rangeFormatting" => {
            route::<DocumentRangeFormattingRequest>(false, layout::range)
        }

        "textDocument/onTypeFormatting" => {
            route::<DocumentOnTypeFormattingRequest>(false, layout::close)
        }

        "textDocument/codeAction" => route::<CodeActionRequest>(false, actions::actions),

        "workspace/willRenameFiles" => route::<WillRenameFilesRequest>(false, files::rename),

        "workspace/executeCommand" => Route {
            needs_types: false,
            answer: Box::new(|snapshot, parameters| {
                let parameters = ExecuteCommandParams::deserialize(parameters)?;

                Ok(serde_json::to_value(actions::command(
                    snapshot,
                    &parameters,
                )?)?)
            }),
        },

        "textDocument/documentSymbol" => route::<DocumentSymbolRequest>(false, symbols::document),
        "textDocument/foldingRange" => route::<FoldingRangeRequest>(false, folding::folding),

        "textDocument/selectionRange" => {
            route::<SelectionRangeRequest>(false, selection::selection)
        }

        "textDocument/documentLink" => route::<DocumentLinkRequest>(false, links::links),
        "textDocument/documentColor" => route::<DocumentColorRequest>(false, colors::colors),

        "textDocument/colorPresentation" => {
            route::<ColorPresentationRequest>(false, colors::presentations)
        }

        "textDocument/semanticTokens/full" => route::<SemanticTokensRequest>(true, tokens::full),

        "textDocument/semanticTokens/full/delta" => {
            route::<SemanticTokensDeltaRequest>(true, tokens::delta)
        }

        "textDocument/semanticTokens/range" => {
            route::<SemanticTokensRangeRequest>(true, tokens::range)
        }

        "textDocument/signatureHelp" => route::<SignatureHelpRequest>(true, signatures::signatures),
        "textDocument/inlayHint" => route::<InlayHintRequest>(true, hints::hints),
        "inlayHint/resolve" => route::<InlayHintResolveRequest>(true, hints::resolve),
        "textDocument/definition" => route::<DefinitionRequest>(true, navigation::definition),

        "textDocument/typeDefinition" => {
            route::<TypeDefinitionRequest>(true, navigation::type_definition)
        }

        "textDocument/documentHighlight" => {
            route::<DocumentHighlightRequest>(true, navigation::highlights)
        }

        "textDocument/references" => route::<ReferencesRequest>(true, navigation::references),
        "textDocument/prepareRename" => route::<PrepareRenameRequest>(true, renaming::prepare),
        "textDocument/rename" => route::<RenameRequest>(true, renaming::rename),

        "textDocument/prepareCallHierarchy" => {
            route::<CallHierarchyPrepareRequest>(true, calls::prepare)
        }

        "callHierarchy/incomingCalls" => {
            route::<CallHierarchyIncomingCallsRequest>(true, calls::incoming)
        }

        "callHierarchy/outgoingCalls" => {
            route::<CallHierarchyOutgoingCallsRequest>(true, calls::outgoing)
        }

        "textDocument/prepareTypeHierarchy" => {
            route::<TypeHierarchyPrepareRequest>(true, classes::prepare)
        }

        "typeHierarchy/supertypes" => {
            route::<TypeHierarchySupertypesRequest>(true, classes::supertypes)
        }

        "typeHierarchy/subtypes" => route::<TypeHierarchySubtypesRequest>(true, classes::subtypes),

        "workspace/symbol" => route::<WorkspaceSymbolRequest>(false, |_, _| Ok(None)),
        _ => return None,
    })
}
