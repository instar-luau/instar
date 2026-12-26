use std::{collections::BTreeMap, ops::Range, path::Path};

use gen_lsp_types::{
    Code, CodeAction, CodeActionKind, CodeActionParams, CodeActionResponse, Diagnostic,
    ExecuteCommandParams, Message, Uri, WorkspaceEdit,
};

use instar_format::organize;
use instar_lint::{Finding, Rule, check, fix, repair, suppress, typed};
use instar_project::Purpose;
use instar_syntax::{Edit, File};

use super::{Error, Result, Snapshot};

pub(crate) const KINDS: [&str; 3] = ["quickfix", FIX_ALL, ORGANIZE];
pub(crate) const COMMANDS: [&str; 3] = ["instar.fixAll", "instar.organizeImports", OPEN];
pub(crate) const OPEN: &str = "instar.openConfiguration";

const FIX_ALL: &str = "source.fixAll.instar";
const ORGANIZE: &str = "source.organizeImports";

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

    if is_wanted("quickfix") {
        actions.extend(fixes(snapshot, parameters, &path, &file)?);
    }

    let all = [
        (FIX_ALL, "Apply safe fixes", repaired as Rewrite),
        (ORGANIZE, "Organize imports", organized as Rewrite),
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
        "instar.fixAll" => repaired,
        "instar.organizeImports" => organized,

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
