use std::{collections::BTreeMap, path::Path, sync::Arc};

use instar_bridge::{Frontend, Position as NativePosition, Range as NativeRange};

use instar_core::{
    lint,
    workspace::{Diagnostics, InvalidSource, Purpose, SymbolOutcome},
};

use tower_lsp_server::{
    gen_lsp_types::{Diagnostic, PublishDiagnosticsParams, Range},
    jsonrpc::{Error, Result},
};

use crate::{
    configuration::Scope,
    document::{self, Document, Encoding},
    error::failure,
    output::diagnostics,
    project::Project,
};

pub(crate) struct Batch {
    checked: BTreeMap<String, SymbolOutcome>,
    sources: BTreeMap<String, Arc<str>>,
    findings: BTreeMap<String, Vec<Diagnostic>>,
    syntax: BTreeMap<String, Vec<Diagnostic>>,
    versions: BTreeMap<String, Option<i32>>,
    should_check_workspace: bool,
}

pub(crate) fn prepare(project: &mut Project) -> Result<(Batch, Vec<PublishDiagnosticsParams>)> {
    let should_check_workspace = project.should_index
        && project.configuration.diagnostic_scope == Scope::Workspace
        && project
            .workspace
            .directory()
            .try_exists()
            .map_err(failure)?;

    let mut modules = if should_check_workspace {
        project.workspace.diagnostics().map_err(failure)?
    } else {
        BTreeMap::new()
    };

    for (module, _) in project
        .documents
        .owned()
        .iter()
        .filter(|(_, document)| document.version.is_some())
    {
        modules.insert(
            module.clone(),
            Diagnostics {
                check: true,
                lint: true,
            },
        );
    }

    let mut checked = BTreeMap::new();
    let mut findings = BTreeMap::new();
    let mut syntax: BTreeMap<String, Vec<Diagnostic>> = BTreeMap::new();

    let mut versions = BTreeMap::new();
    let mut sources = BTreeMap::new();

    for (module, selection) in modules {
        if !project.is_owner(&module) {
            continue;
        }

        findings.entry(module.clone()).or_default();
        let symbols = project.workspace.symbols(&module).map_err(failure)?;

        let symbols: &SymbolOutcome = if selection.check {
            checked.entry(module.clone()).or_insert(symbols)
        } else {
            &symbols
        };

        let should_lint = selection.lint
            && !project
                .workspace
                .is_excluded(&module, Purpose::Lint)
                .map_err(failure)?;

        if let SymbolOutcome::Invalid(invalid) = symbols
            && (should_lint
                || selection.check
                    && !project
                        .workspace
                        .is_excluded(&module, Purpose::Check)
                        .map_err(failure)?)
        {
            environment(project, &module, invalid, &mut findings, &mut versions)?;
        }

        if !should_lint {
            continue;
        }

        let source = project.snapshot(&module)?;
        sources.insert(module.clone(), Arc::clone(&source.text));
        let settings = project.workspace.linting(&module).map_err(failure)?;

        let SymbolOutcome::Ready(symbols) = symbols else {
            continue;
        };

        let result = source.findings(settings, Arc::clone(symbols));
        let diagnostics = syntax.entry(module).or_default();

        match result {
            Ok(findings) => {
                for finding in findings.iter() {
                    diagnostics.push(diagnostics::finding(
                        source.range(finding.range.clone(), project.encoding)?,
                        finding.rule.clone(),
                        finding.severity,
                        finding.message.clone(),
                    ));
                }
            }

            Err(failure) => {
                let (code, error) = match failure {
                    lint::Failure::Syntax(error) => ("syntax", error),
                    lint::Failure::Directive(error) => ("lint", error),
                };

                diagnostics.push(diagnostics::error(
                    source.range(error.range, project.encoding)?,
                    code,
                    error.message,
                ));
            }
        }
    }

    let mut preview = Vec::new();

    for (module, diagnostics) in &findings {
        let lint = syntax.get(module).map_or(&[][..], Vec::as_slice);

        if !diagnostics.is_empty() || !lint.is_empty() {
            project.published.insert(module.clone());
            let diagnostics = diagnostics.iter().chain(lint).cloned().collect();
            preview.push(publication(project, module, diagnostics, &versions)?);
        }
    }

    Ok((
        Batch {
            checked,
            sources,
            findings,
            syntax,
            versions,
            should_check_workspace,
        },
        preview,
    ))
}

pub(crate) fn check(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    batch: Batch,
) -> Result<Vec<PublishDiagnosticsParams>> {
    let Batch {
        checked,
        sources,
        mut findings,
        syntax,
        versions,
        should_check_workspace,
    } = batch;

    for (module, source) in sources {
        if project.snapshot(&module)?.text != source {
            return Err(Error::content_modified());
        }
    }

    for module in checked.keys().skip(1) {
        frontend.queue(module).map_err(failure)?;
    }

    for (module, symbols) in &checked {
        for diagnostic in frontend.check(module).map_err(failure)? {
            let is_physical =
                !diagnostic.module.is_empty() && Path::new(&diagnostic.module).is_absolute();

            let target = if is_physical {
                diagnostic.module.as_str()
            } else {
                module
            };

            let invalid = match symbols {
                SymbolOutcome::Invalid(invalid) if invalid.path == Path::new(target) => {
                    Some(invalid)
                }

                _ => None,
            };

            let is_conflicting = invalid.is_some_and(|invalid| {
                project.documents.get(target).is_some_and(|document| {
                    document.version.is_some() && document.text != invalid.text
                })
            });

            let destination = if is_conflicting {
                module.as_str()
            } else {
                target
            };

            if !project.is_owner(destination)
                || (!should_check_workspace && !checked.contains_key(destination))
                || project
                    .workspace
                    .is_excluded(destination, Purpose::Check)
                    .map_err(failure)?
            {
                continue;
            }

            let source = if let Some(invalid) = invalid {
                Document::new(
                    document::uri(Path::new(target))?,
                    Arc::clone(&invalid.text),
                    None,
                    0,
                )?
            } else {
                project.snapshot(target)?
            };

            let range = if is_physical {
                source.native_range(
                    NativeRange {
                        start: NativePosition {
                            line: diagnostic.start_line,
                            column: diagnostic.start_column,
                        },
                        end: NativePosition {
                            line: diagnostic.end_line,
                            column: diagnostic.end_column,
                        },
                    },
                    project.encoding,
                )?
            } else {
                Range::default()
            };

            let (range, message) = if is_conflicting {
                (
                    Range::default(),
                    diagnostics::conflict(target, range.start, &diagnostic.message),
                )
            } else {
                (range, diagnostic.message)
            };

            findings
                .entry(destination.to_owned())
                .or_default()
                .push(diagnostics::native(range, diagnostic.code, message));
        }
    }

    let published = findings
        .iter()
        .chain(&syntax)
        .filter(|(_, diagnostics)| !diagnostics.is_empty())
        .map(|(module, _)| module.clone())
        .collect();

    let publications = publications(project, findings, syntax, &versions)?;
    project.published = published;

    Ok(publications)
}

fn publications(
    project: &Project,
    mut findings: BTreeMap<String, Vec<Diagnostic>>,
    syntax: BTreeMap<String, Vec<Diagnostic>>,
    versions: &BTreeMap<String, Option<i32>>,
) -> Result<Vec<PublishDiagnosticsParams>> {
    for (module, diagnostics) in syntax {
        findings.entry(module).or_default().extend(diagnostics);
    }

    for module in &project.published {
        findings.entry(module.clone()).or_default();
    }

    findings
        .into_iter()
        .map(|(module, diagnostics)| publication(project, &module, diagnostics, versions))
        .collect()
}

fn publication(
    project: &Project,
    module: &str,
    diagnostics: Vec<Diagnostic>,
    versions: &BTreeMap<String, Option<i32>>,
) -> Result<PublishDiagnosticsParams> {
    let document = project.documents.get(module);

    let uri = match document {
        Some(document) => document.uri.clone(),
        None => document::uri(Path::new(module))?,
    };

    let version = versions
        .get(module)
        .copied()
        .unwrap_or_else(|| document.and_then(|source| source.version));

    Ok(diagnostics::publication(uri, version, diagnostics))
}

fn environment(
    project: &Project,
    module: &str,
    invalid: &InvalidSource,
    findings: &mut BTreeMap<String, Vec<Diagnostic>>,
    versions: &mut BTreeMap<String, Option<i32>>,
) -> Result<()> {
    let target = &invalid.path;
    let uri = document::uri(target)?;

    let snapshot = Document::new(uri.clone(), Arc::clone(&invalid.text), None, 0)?;
    let range = snapshot.range(invalid.error.range.clone(), project.encoding)?;
    let position = snapshot.position(invalid.error.range.start, Encoding::Scalars)?;

    let captured = target
        .to_str()
        .and_then(|module| project.documents.get(module))
        .filter(|document| document.version.is_some());

    let is_matching = captured.is_none_or(|document| document.text == invalid.text);

    if let Some(target) = target.to_str()
        && project.is_owner(target)
        && is_matching
    {
        versions.insert(
            target.to_owned(),
            captured.and_then(|document| document.version),
        );

        findings
            .entry(target.to_owned())
            .or_default()
            .push(diagnostics::error(
                range,
                "syntax",
                invalid.error.message.clone(),
            ));

        return Ok(());
    }

    let related = is_matching.then_some((uri, range));

    findings
        .entry(module.to_owned())
        .or_default()
        .push(diagnostics::environment(
            &invalid.path,
            position,
            &invalid.error.message,
            related,
        ));

    Ok(())
}
