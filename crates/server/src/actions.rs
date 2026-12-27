use std::{collections::BTreeMap, ops::Range, path::Path};

use gen_lsp_types::{
    Code, CodeAction, CodeActionKind, CodeActionParams, CodeActionResponse, Diagnostic,
    ExecuteCommandParams, Message, Uri, WorkspaceEdit,
};

use instar_format::organize;
use instar_lint::{Finding, Report, Rule, check, fix, repair, suppress, typed};
use instar_project::Purpose;
use instar_syntax::{Edit, File, extract_variable, inline_variable};

use super::{Error, Result, Snapshot, imports, signatures};

const QUICK_FIX: &str = "quickfix";
const EXTRACT: &str = "refactor.extract";
const INLINE: &str = "refactor.inline";

struct Source {
    kind: &'static str,
    command: &'static str,
    title: &'static str,
    rewrite: fn(&Snapshot, &Path, &File) -> Result<Vec<Edit>>,
}

const SOURCES: [Source; 3] = [
    Source {
        kind: "source.fixAll",
        command: "instar.fixAll",
        title: "Apply safe fixes",
        rewrite: repaired,
    },
    Source {
        kind: "source.addMissingImports",
        command: "instar.addMissingImports",
        title: "Add missing imports",
        rewrite: completed,
    },
    Source {
        kind: "source.organizeImports",
        command: "instar.organizeImports",
        title: "Organize imports",
        rewrite: organized,
    },
];

const UNKNOWN_SYMBOL: i32 = 1001;

pub(crate) fn kinds() -> Vec<&'static str> {
    [QUICK_FIX, EXTRACT, INLINE]
        .into_iter()
        .chain(SOURCES.map(|source| source.kind))
        .collect()
}

pub(crate) fn commands() -> [&'static str; SOURCES.len()] {
    SOURCES.map(|source| source.command)
}

pub(crate) fn actions(
    snapshot: &Snapshot,
    parameters: &CodeActionParams,
) -> Result<Option<Vec<CodeActionResponse>>> {
    let (path, file) = snapshot.open(&parameters.text_document.uri)?;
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

    for source in SOURCES {
        if !is_wanted(source.kind) {
            continue;
        }

        let edits = (source.rewrite)(snapshot, &path, &file).unwrap_or_default();

        if !edits.is_empty() {
            actions.push(CodeAction {
                title: source.title.to_owned(),
                kind: Some(CodeActionKind::from(source.kind.to_owned())),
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
    let keyword = snapshot.project.style(path)?.binding.keyword();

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
        let Range { start, end } = snapshot.bytes(file, diagnostic.range);

        Some(Report {
            start,
            end,
            rule,
            message: message.clone(),
        })
    });

    let mut findings = check(file, &settings.lint, &names.symbols).unwrap_or_default();
    findings.extend(typed(file, &settings.lint, &findings, reports).unwrap_or_default());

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
    let name = &parameters.command;

    let Some(source) = SOURCES.into_iter().find(|source| source.command == name) else {
        return Err(Error::Invalid(format!("There is no command `{name}`.")));
    };

    let Some([argument]) = parameters.arguments.as_deref() else {
        return Err(Error::Invalid(
            "Expected the address of one file.".to_owned(),
        ));
    };

    let uri: Uri = serde_json::from_value(argument.clone())?;
    let (path, file) = snapshot.open(&uri)?;
    let edits = (source.rewrite)(snapshot, &path, &file)?;

    if edits.is_empty() {
        return Ok(None);
    }

    snapshot.changes(BTreeMap::from([(path, edits)])).map(Some)
}
