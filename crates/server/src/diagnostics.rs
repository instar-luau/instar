use std::{ops::Range, sync::Arc};

use gen_lsp_types::{Code, Diagnostic, DiagnosticSeverity, DiagnosticTag, Message};
use instar_assets::Names;
use instar_lint::{Rule, Severity, check};
use instar_project::{Origin, Problem, Settings};
use instar_syntax::{Change, File};
use instar_types::{Finding, Kind};
use line_index::LineIndex;

use super::Encoding;

const SYNTAX: &str = "syntax";

pub(crate) struct Reporter<'text> {
    pub(crate) text: &'text str,
    pub(crate) lines: &'text LineIndex,
    pub(crate) encoding: Encoding,
}

impl Reporter<'_> {
    fn diagnostic(
        &self,
        range: &Range<usize>,
        severity: DiagnosticSeverity,
        code: &str,
        message: &str,
    ) -> Diagnostic {
        Diagnostic {
            range: self.encoding.range(self.text, self.lines, range),
            severity: Some(severity),
            code: Some(Code::String(code.to_owned())),
            source: Some("instar".to_owned()),
            message: Message::String(message.to_owned()),
            ..Diagnostic::default()
        }
    }

    pub(crate) fn problem(&self, problem: &Problem) -> Diagnostic {
        let (severity, code) = match problem.origin {
            Origin::Settings | Origin::Luau => (DiagnosticSeverity::Error, "settings"),
            Origin::Instances => (DiagnosticSeverity::Warning, "instances"),
            Origin::Declarations => (DiagnosticSeverity::Error, SYNTAX),
        };

        self.diagnostic(&problem.range, severity, code, &problem.message)
    }

    pub(crate) fn finding(&self, range: &Range<usize>, finding: &Finding) -> Diagnostic {
        let diagnostic =
            self.diagnostic(range, DiagnosticSeverity::Error, SYNTAX, &finding.message);

        match finding.kind {
            Kind::Syntax => diagnostic,

            Kind::Luau(code) => Diagnostic {
                code: Some(Code::Int(code)),
                source: Some("luau".to_owned()),
                ..diagnostic
            },
        }
    }
}

pub(crate) fn lint(
    file: &File,
    settings: &Settings,
    names: &Names,
    encoding: Encoding,
) -> Vec<Diagnostic> {
    let reporter = Reporter {
        text: file.text(),
        lines: file.lines(),
        encoding,
    };

    if file.errors().len() > 0 {
        return file
            .errors()
            .map(|error| {
                reporter.diagnostic(
                    &error.range,
                    DiagnosticSeverity::Error,
                    SYNTAX,
                    &error.message,
                )
            })
            .collect();
    }

    let findings = match check(file, &settings.lint, &names.symbols) {
        Ok(findings) => findings,

        Err(error) => {
            return vec![reporter.diagnostic(
                &error.range,
                DiagnosticSeverity::Error,
                "lint",
                &error.message,
            )];
        }
    };

    findings
        .into_iter()
        .filter_map(|finding| {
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
                ..reporter.diagnostic(
                    &finding.range,
                    severity,
                    finding.rule.name(),
                    &finding.message,
                )
            })
        })
        .collect()
}

pub(crate) struct Checked {
    pub(crate) text: Arc<str>,
    pub(crate) findings: Vec<Finding>,
}

impl Checked {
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

        let has_syntax = linted
            .iter()
            .any(|diagnostic| diagnostic.code == Some(Code::String(SYNTAX.to_owned())));

        let change = (*self.text != *text).then(|| Change::new(&self.text, text));

        self.findings
            .iter()
            .filter(|finding| !(has_syntax && finding.kind == Kind::Syntax))
            .filter_map(|finding| {
                let range = match change {
                    None => finding.range(),
                    Some(change) => change.after(finding.start)?..change.after(finding.end)?,
                };

                Some(reporter.finding(&range, finding))
            })
            .collect()
    }
}
