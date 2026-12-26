use std::{collections::BTreeMap, ops::Range, path::Path};

use gen_lsp_types::{
    Code, CodeAction, CodeActionKind, CodeActionParams, CodeActionResponse, Diagnostic,
    ExecuteCommandParams, Message, Uri, WorkspaceEdit,
};

use instar_format::organize;
use instar_lint::{Finding, Rule, check, fix, repair, suppress, typed};
use instar_project::{Binding, Purpose};
use instar_syntax::{Edit, File, extract_variable, inline_variable};

use super::{Error, Result, Snapshot, imports, signatures};

pub(crate) const KINDS: [&str; 6] = [
    QUICK_FIX,
    EXTRACT,
    INLINE,
    FIX_ALL,
    ADD_MISSING_IMPORTS,
    ORGANIZE_IMPORTS,
];

const QUICK_FIX: &str = "quickfix";
const EXTRACT: &str = "refactor.extract";
const INLINE: &str = "refactor.inline";
const FIX_ALL: &str = "source.fixAll";
const ADD_MISSING_IMPORTS: &str = "source.addMissingImports";
const ORGANIZE_IMPORTS: &str = "source.organizeImports";

pub(crate) const COMMANDS: [&str; 4] = [
    FIX_ALL_COMMAND,
    ADD_MISSING_IMPORTS_COMMAND,
    ORGANIZE_IMPORTS_COMMAND,
    OPEN_CONFIGURATION_COMMAND,
];

const FIX_ALL_COMMAND: &str = "instar.fixAll";
const ADD_MISSING_IMPORTS_COMMAND: &str = "instar.addMissingImports";
const ORGANIZE_IMPORTS_COMMAND: &str = "instar.organizeImports";
pub(crate) const OPEN_CONFIGURATION_COMMAND: &str = "instar.openConfiguration";

const UNKNOWN_SYMBOL: i32 = 1001;

pub(crate) fn actions(
    snapshot: &Snapshot,
    parameters: &CodeActionParams,
) -> Result<Option<Vec<CodeActionResponse>>> {
    let path = snapshot.path(&parameters.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let only = parameters.context.only.as_deref();

    let is_wanted = |kind: &str| {
        only.is_none_or(|kinds| {
            kinds.iter().any(|wanted| {
                let wanted = String::from(wanted.clone());

                kind.strip_prefix(wanted.as_str()).is_some_and(|rest| {
                    wanted.is_empty() || rest.is_empty() || rest.starts_with('.')
                })
            })
        })
    };

    let mut actions = Vec::new();

    if is_wanted(QUICK_FIX) {
        actions.extend(imported(snapshot, parameters, &path, &file)?);
        actions.extend(fixes(snapshot, parameters, &path, &file)?);
    }

    let range = snapshot.bytes(&file, parameters.range);

    let refactored = if range.is_empty() && is_wanted(INLINE) {
        inline_variable(&file, range.start)
            .map(|(name, edits)| (INLINE, format!("Inline `{name}`"), edits))
    } else if !range.is_empty() && is_wanted(EXTRACT) {
        extracted(snapshot, &path, &file, &range)?
            .map(|edits| (EXTRACT, "Extract to variable".to_owned(), edits))
    } else {
        None
    };

    if let Some((kind, title, edits)) = refactored {
        actions.push(CodeAction {
            title,
            kind: Some(CodeActionKind::from(kind.to_owned())),
            edit: Some(snapshot.changes(BTreeMap::from([(path.clone(), edits)]))?),
            ..CodeAction::default()
        });
    }

    let all = [
        (FIX_ALL, "Apply safe fixes", repaired as Rewrite),
        (
            ADD_MISSING_IMPORTS,
            "Add missing imports",
            completed as Rewrite,
        ),
        (ORGANIZE_IMPORTS, "Organize imports", organized as Rewrite),
    ];

    for (kind, title, rewrite) in all {
        if !is_wanted(kind) {
            continue;
        }

        let edits = rewrite(snapshot, &path, &file).unwrap_or_default();

        if !edits.is_empty() {
            actions.push(CodeAction {
                title: title.to_owned(),
                kind: Some(CodeActionKind::from(kind.to_owned())),
                edit: Some(snapshot.changes(BTreeMap::from([(path.clone(), edits)]))?),
                ..CodeAction::default()
            });
        }
    }

    Ok(Some(
        actions
            .into_iter()
            .map(CodeActionResponse::CodeAction)
            .collect(),
    ))
}

type Rewrite = fn(&Snapshot, &Path, &File) -> Result<Vec<Edit>>;

fn repaired(snapshot: &Snapshot, path: &Path, file: &File) -> Result<Vec<Edit>> {
    if !snapshot.project.is_selected(path, Purpose::Lint)? {
        return Ok(Vec::new());
    }

    let settings = snapshot.project.settings(path)?;
    let names = snapshot.library.names(&snapshot.project, path)?;
    let repaired = repair(file, &settings.lint, &names.symbols);

    Ok(Edit::between(file.text(), repaired.text())
        .into_iter()
        .collect())
}

fn completed(snapshot: &Snapshot, path: &Path, file: &File) -> Result<Vec<Edit>> {
    let completed = imports::completed(snapshot, path, file)?;

    Ok(Edit::between(file.text(), completed.text())
        .into_iter()
        .collect())
}

fn imported(
    snapshot: &Snapshot,
    parameters: &CodeActionParams,
    path: &Path,
    file: &File,
) -> Result<Vec<CodeAction>> {
    let range = snapshot.bytes(file, parameters.range);
    let mut actions: Vec<CodeAction> = Vec::new();

    for missing in imports::missing(snapshot, path, file)? {
        if !is_touching(&range, &missing.range) {
            continue;
        }

        let diagnostics: Vec<_> = parameters
            .context
            .diagnostics
            .iter()
            .filter(|diagnostic| {
                is_unknown(diagnostic) && snapshot.bytes(file, diagnostic.range) == missing.range
            })
            .cloned()
            .collect();

        for (position, repair) in imports::repairs(snapshot, path, file, &missing)?
            .into_iter()
            .enumerate()
        {
            if actions.iter().any(|action| action.title == repair.title) {
                continue;
            }

            actions.push(CodeAction {
                title: repair.title,
                kind: Some(CodeActionKind::QuickFix),
                diagnostics: (!diagnostics.is_empty()).then(|| diagnostics.clone()),
                is_preferred: (position == 0).then_some(true),
                edit: Some(snapshot.changes(BTreeMap::from([(path.to_owned(), repair.edits)]))?),
                ..CodeAction::default()
            });
        }
    }

    Ok(actions)
}

fn is_unknown(diagnostic: &Diagnostic) -> bool {
    match &diagnostic.code {
        Some(Code::Int(code)) => *code == UNKNOWN_SYMBOL,

        Some(Code::String(rule)) => {
            [Rule::UnknownGlobal.name(), Rule::UnknownType.name()].contains(&rule.as_str())
        }

        None => false,
    }
}

fn extracted(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    range: &Range<usize>,
) -> Result<Option<Vec<Edit>>> {
    let keyword = match snapshot.project.style(path)?.binding {
        Binding::Local => "local",
        Binding::Const => "const",
    };

    let Some(extraction) = extract_variable(file, range, keyword) else {
        return Ok(None);
    };

    if let Some(arguments) = extraction.arguments {
        let found = signatures::find(snapshot, path, arguments)?;
        let is_chosen = found.iter().any(|signature| signature.is_chosen);

        let is_single = found
            .iter()
            .filter(|signature| signature.is_chosen || !is_chosen)
            .all(|signature| signature.is_single);

        if found.is_empty() || !is_single {
            return Ok(None);
        }
    }

    Ok(Some(extraction.edits))
}

fn organized(snapshot: &Snapshot, path: &Path, file: &File) -> Result<Vec<Edit>> {
    if !snapshot.project.is_selected(path, Purpose::Format)? {
        return Ok(Vec::new());
    }

    let settings = snapshot.project.settings(path)?;

    organize(file, &settings.format).map_err(|error| {
        Error::Refused(format!(
            "Could not organize the imports of this file. {}",
            error.message
        ))
    })
}

fn fixes(
    snapshot: &Snapshot,
    parameters: &CodeActionParams,
    path: &Path,
    file: &File,
) -> Result<Vec<CodeAction>> {
    if !snapshot.project.is_selected(path, Purpose::Lint)? {
        return Ok(Vec::new());
    }

    let settings = snapshot.project.settings(path)?;
    let names = snapshot.library.names(&snapshot.project, path)?;
    let known = &parameters.context.diagnostics;
    let range = snapshot.bytes(file, parameters.range);
    let mut actions: Vec<CodeAction> = Vec::new();

    let reports = known.iter().filter_map(|diagnostic| {
        let (Some(Code::String(name)), Message::String(message)) =
            (&diagnostic.code, &diagnostic.message)
        else {
            return None;
        };

        let rule = Rule::named(name).ok().filter(|rule| rule.needs_types())?;

        Some((
            rule,
            snapshot.bytes(file, diagnostic.range),
            message.clone(),
        ))
    });

    let typed = typed(file, &settings.lint, &names.symbols, reports).unwrap_or_default();

    let findings = check(file, &settings.lint, &names.symbols)
        .unwrap_or_default()
        .into_iter()
        .chain(typed);

    for finding in findings {
        let diagnostics: Vec<_> = known
            .iter()
            .filter(|diagnostic| is_about(snapshot, file, diagnostic, &finding))
            .cloned()
            .collect();

        if !is_touching(&range, &finding.range)
            || settings.lint.severity(finding.rule).is_none()
            || !known.is_empty() && diagnostics.is_empty()
        {
            continue;
        }

        let fixes = fix(file, &finding);
        let count = fixes.len();

        for (position, fix) in fixes
            .into_iter()
            .chain(suppress(file, &finding))
            .enumerate()
        {
            let edit = snapshot.changes(BTreeMap::from([(path.to_owned(), fix.edits)]))?;

            if actions
                .iter()
                .any(|action| action.edit.as_ref() == Some(&edit))
            {
                continue;
            }

            actions.push(CodeAction {
                title: fix.title,
                kind: Some(CodeActionKind::QuickFix),
                diagnostics: (!diagnostics.is_empty()).then(|| diagnostics.clone()),
                is_preferred: (position == 0 && count > 0).then_some(true),
                edit: Some(edit),
                ..CodeAction::default()
            });
        }
    }

    Ok(actions)
}

fn is_about(snapshot: &Snapshot, file: &File, diagnostic: &Diagnostic, finding: &Finding) -> bool {
    matches!(&diagnostic.code, Some(Code::String(rule)) if rule == finding.rule.name())
        && is_touching(&snapshot.bytes(file, diagnostic.range), &finding.range)
}

fn is_touching(left: &Range<usize>, right: &Range<usize>) -> bool {
    if left.is_empty() {
        right.start <= left.start && left.start <= right.end
    } else {
        left.start < right.end && right.start < left.end
    }
}

pub(crate) fn command(
    snapshot: &Snapshot,
    parameters: &ExecuteCommandParams,
) -> Result<Option<WorkspaceEdit>> {
    let rewrite: Rewrite = match parameters.command.as_str() {
        FIX_ALL_COMMAND => repaired,
        ADD_MISSING_IMPORTS_COMMAND => completed,
        ORGANIZE_IMPORTS_COMMAND => organized,

        name => {
            return Err(Error::Invalid(format!("There is no command `{name}`.")));
        }
    };

    let Some([argument]) = parameters.arguments.as_deref() else {
        return Err(Error::Invalid(
            "Expected the address of one file.".to_owned(),
        ));
    };

    let uri: Uri = serde_json::from_value(argument.clone())?;
    let path = snapshot.path(&uri)?;
    let file = snapshot.project.file(&path)?;
    let edits = rewrite(snapshot, &path, &file)?;

    if edits.is_empty() {
        return Ok(None);
    }

    snapshot.changes(BTreeMap::from([(path, edits)])).map(Some)
}
