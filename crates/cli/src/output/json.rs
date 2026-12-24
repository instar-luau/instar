use std::{
    io::{self, Write as _},
    path::Path,
    sync::Arc,
};

use eyre::{Result, WrapErr as _};
use serde_json::json;

use super::{Terminal, relative, source::Source};
use crate::finding::{Finding, Severity};

pub(crate) fn json(terminal: &Terminal, root: &Path, findings: &[Finding]) -> Result<()> {
    let mut output = String::new();
    let mut previous: Option<Source> = None;

    for finding in findings {
        let severity = match finding.severity {
            Severity::Failure | Severity::Error => "error",
            Severity::Warning => "warn",
            Severity::Information => "info",
            Severity::Hint => "hint",
        };

        let labels = finding.place.as_ref().map(|place| {
            let source = previous
                .take_if(|source| source.has_text(&place.text))
                .unwrap_or_else(|| {
                    let name = relative(root, &place.path).display().to_string();

                    Source::new(name, Arc::clone(&place.text))
                });

            let position = |offset| {
                let (line, column) = source.position(offset);

                json!({ "line": line, "column": column })
            };

            let label = json!({
                "path": source.name,
                "start": position(place.range.start),
                "end": position(place.range.end),
                "message": null,
                "primary": true,
            });

            previous = Some(source);

            label
        });

        let line = json!({
            "code": finding.code,
            "severity": severity,
            "message": finding.message,
            "labels": labels.as_slice(),
        });

        output.push_str(&line.to_string());
        output.push('\n');
    }

    terminal
        .bar
        .suspend(|| io::stdout().lock().write_all(output.as_bytes()))
        .wrap_err("Could not write findings to stdout.")
}
