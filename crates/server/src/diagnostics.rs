use std::{collections::BTreeSet, ops::Range, path::Path, sync::Arc};

use gen_lsp_types::{Code, Diagnostic, DiagnosticSeverity, DiagnosticTag, Message};
use instar_assets::Names;
use instar_lint::{Report, Rule, Severity, check, typed};
use instar_project::{Origin, Problem, Project, Settings};
use instar_syntax::{Change, Error};
use instar_types::{Finding, Kind};
use line_index::LineIndex;

use super::{Encoding, Result, Snapshot};

const SYNTAX: &str = "syntax";

pub(crate) struct Reporter<'text> {
    pub(crate) text: &'text str,
    pub(crate) lines: &'text LineIndex,
    pub(crate) encoding: Encoding,
}

impl Reporter<'_> {
    fn place(&self, range: &Range<usize>, diagnostic: Diagnostic) -> Diagnostic {
        Diagnostic {
            range: self.encoding.range(self.text, self.lines, range),
            ..diagnostic
        }
    }

    pub(crate) fn problem(&self, problem: &Problem) -> Diagnostic {
        let (severity, code) = match problem.origin {
            Origin::Settings | Origin::Luau => (DiagnosticSeverity::Error, "settings"),
            Origin::Instances => (DiagnosticSeverity::Warning, "instances"),
            Origin::Declarations => (DiagnosticSeverity::Error, SYNTAX),
        };

        self.place(&problem.range, diagnostic(severity, code, &problem.message))
    }
}

fn diagnostic(severity: DiagnosticSeverity, code: &str, message: &str) -> Diagnostic {
    Diagnostic {
        severity: Some(severity),
        code: Some(Code::String(code.to_owned())),
        source: Some("instar".to_owned()),
        message: Message::String(message.to_owned()),
        ..Diagnostic::default()
    }
}

fn warning(settings: &Settings, finding: &instar_lint::Finding) -> Option<Diagnostic> {
    let severity = match settings.lint.severity(finding.rule)? {
        Severity::Error => DiagnosticSeverity::Error,
        Severity::Warning => DiagnosticSeverity::Warning,
        Severity::Information => DiagnosticSeverity::Information,
        Severity::Hint => DiagnosticSeverity::Hint,
    };

    let tag = match finding.rule {
        Rule::UnusedVariable => Some(DiagnosticTag::Unnecessary),
        Rule::DeprecatedApi => Some(DiagnosticTag::Deprecated),
        _ => None,
    };

    Some(Diagnostic {
        tags: tag.map(|tag| vec![tag]),
        ..diagnostic(severity, finding.rule.name(), &finding.message)
    })
}

fn mistake(code: &str, error: &Error) -> Diagnostic {
    diagnostic(DiagnosticSeverity::Error, code, &error.message)
}

/// What the linter found in a file, and what it depended on.
pub(crate) struct Linted {
    text: Arc<str>,
    settings: Arc<Settings>,
    findings: Vec<instar_lint::Finding>,

    pub(crate) names: Arc<Names>,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

impl Linted {
    /// Lints a file, or returns nothing if the known result still applies.
    pub(crate) fn new(
        snapshot: &Snapshot,
        path: &Path,
        known: Option<&Self>,
    ) -> Result<Option<Self>> {
        let project = &snapshot.project;
        let text = project.text(path)?;
        let settings = project.settings(path)?;
        let names = snapshot.library.names(project, path)?;

        if known.is_some_and(|known| {
            Arc::ptr_eq(&known.text, &text)
                && Arc::ptr_eq(&known.settings, &settings)
                && Arc::ptr_eq(&known.names, &names)
        }) {
            return Ok(None);
        }

        let file = project.file(path)?;

        let reporter = Reporter {
            text: file.text(),
            lines: file.lines(),
            encoding: snapshot.client.encoding,
        };

        let mut findings = Vec::new();

        let mut diagnostics: Vec<_> = file
            .errors()
            .map(|error| reporter.place(&error.range, mistake(SYNTAX, &error)))
            .collect();

        match check(&file, &settings.lint, &names.symbols) {
            Ok(found) => findings = found,
            Err(error) => diagnostics.push(reporter.place(&error.range, mistake("lint", &error))),
        }

        diagnostics.extend(findings.iter().filter_map(|finding| {
            Some(reporter.place(&finding.range, warning(&settings, finding)?))
        }));

        Ok(Some(Self {
            text,
            settings,
            findings,
            names,
            diagnostics,
        }))
    }
}

/// What a check found in a file that can change afterwards.
pub(crate) struct Checked {
    text: Arc<str>,
    found: Vec<(Range<usize>, Diagnostic)>,
}

impl Checked {
    /// Combines errors with the warnings that the linter did not find itself.
    ///
    /// Without a linted file, the warnings do not apply.
    pub(crate) fn new(
        project: &Project,
        path: &Path,
        findings: &[Finding],
        warnings: BTreeSet<Report>,
        linted: Option<&Linted>,
    ) -> Result<Self> {
        let mut found: Vec<_> = findings
            .iter()
            .map(|finding| {
                let error = diagnostic(DiagnosticSeverity::Error, SYNTAX, &finding.message);

                let error = match finding.kind {
                    Kind::Syntax => error,

                    Kind::Luau(code) => Diagnostic {
                        code: Some(Code::Int(code)),
                        source: Some("luau".to_owned()),
                        ..error
                    },
                };

                (finding.range(), error)
            })
            .collect();

        if let Some(linted) = linted.filter(|_| !warnings.is_empty()) {
            let settings = &linted.settings;

            let warnings = typed(
                &project.file(path)?,
                &settings.lint,
                &linted.findings,
                warnings,
            )
            .unwrap_or_default();

            found.extend(
                warnings.iter().filter_map(|finding| {
                    Some((finding.range.clone(), warning(settings, finding)?))
                }),
            );
        }

        Ok(Self {
            text: project.text(path)?,
            found,
        })
    }

    pub(crate) fn diagnostics(
        &self,
        text: &str,
        encoding: Encoding,
        linted: &[Diagnostic],
    ) -> Vec<Diagnostic> {
        let lines = LineIndex::new(text);

        let reporter = Reporter {
            text,
            lines: &lines,
            encoding,
        };

        let is_syntax = |diagnostic: &Diagnostic| matches!(&diagnostic.code, Some(Code::String(code)) if code == SYNTAX);

        let has_syntax = linted.iter().any(is_syntax);
        let change = (*self.text != *text).then(|| Change::new(&self.text, text));

        self.found
            .iter()
            .filter(|(_, diagnostic)| !(has_syntax && is_syntax(diagnostic)))
            .filter_map(|(range, diagnostic)| {
                let range = match change {
                    None => range.clone(),
                    Some(change) => change.after(range.start)?..change.after(range.end)?,
                };

                Some(reporter.place(&range, diagnostic.clone()))
            })
            .collect()
    }
}
