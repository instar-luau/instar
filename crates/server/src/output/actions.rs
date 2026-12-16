use tower_lsp_server::gen_lsp_types::{
    CodeAction, CodeActionKind, CodeActionResponse, Diagnostic, WorkspaceEdit,
};

pub(crate) fn fix(
    title: &str,
    edit: WorkspaceEdit,
    diagnostics: Vec<Diagnostic>,
    is_preferred: bool,
) -> CodeActionResponse {
    offer(title, "quickfix", edit, diagnostics, is_preferred)
}

pub(crate) fn fix_all(edit: WorkspaceEdit) -> CodeActionResponse {
    offer(
        "Apply safe fixes",
        "source.fixAll.instar",
        edit,
        Vec::new(),
        false,
    )
}

pub(crate) fn organize(edit: WorkspaceEdit) -> CodeActionResponse {
    offer(
        "Organize imports",
        "source.organizeImports",
        edit,
        Vec::new(),
        false,
    )
}

fn offer(
    title: &str,
    kind: &str,
    edit: WorkspaceEdit,
    diagnostics: Vec<Diagnostic>,
    is_preferred: bool,
) -> CodeActionResponse {
    CodeActionResponse::CodeAction(CodeAction {
        title: title.to_owned(),
        kind: Some(CodeActionKind::from(kind.to_owned())),
        diagnostics: (!diagnostics.is_empty()).then_some(diagnostics),
        edit: Some(edit),
        is_preferred: is_preferred.then_some(true),
        ..CodeAction::default()
    })
}
