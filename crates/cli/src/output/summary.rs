use std::time::Instant;

use super::{Terminal, plural};
use crate::{arguments::Operation, files::Report, finding::Severity};

pub(crate) fn summarize(
    terminal: &Terminal,
    operation: &Operation,
    report: &Report,
    started: Instant,
) {
    let files = report.files.len();
    let errors = report.count(Severity::Failure) + report.count(Severity::Error);
    let warnings = report.count(Severity::Warning);
    let changed = report.changed();
    let should_list = operation.should_list();
    let should_preview = operation.should_preview();

    let action = console::style(match operation {
        Operation::Check(_) => "Checked",
        Operation::Format(_) if should_list => "Checked formatting of",
        Operation::Format(_) if should_preview => "Previewed formatting for",
        Operation::Format(_) => "Formatted",
        Operation::Lint(_) if should_preview => "Previewed fixes for",
        Operation::Lint(_) => "Linted",
    })
    .for_stderr()
    .bold();

    let action = if errors > 0 {
        action.red()
    } else if warnings > 0 || (should_list && changed > 0) {
        action.yellow()
    } else {
        action.green()
    };

    let mut details = Vec::new();

    if errors > 0 {
        details.push(plural(errors, "error", "errors"));
    }

    if warnings > 0 {
        details.push(plural(warnings, "warning", "warnings"));
    }

    if changed > 0 {
        details.push(if should_list {
            plural(changed, "file needs formatting", "files need formatting")
        } else if should_preview {
            plural(changed, "file would change", "files would change")
        } else {
            plural(changed, "file changed", "files changed")
        });
    }

    let details = if !details.is_empty() {
        format!("{}.", details.join(terminal.separator()))
    } else if files == 0 {
        "No files selected.".to_owned()
    } else {
        match operation {
            Operation::Check(_) => "No errors.",
            Operation::Format(_) if should_list => "All files are formatted.",
            Operation::Format(_) => "No changes needed.",
            Operation::Lint(_) if should_preview => "No changes needed.",
            Operation::Lint(_) => "No errors or warnings.",
        }
        .to_owned()
    };

    let has_findings = !report.findings.is_empty() && !operation.should_print_json();

    if has_findings || (should_list && changed > 0) {
        terminal.tell("");
    }

    terminal.tell(format_args!(
        "{action} {} in {:.2}s\n  {details}",
        plural(files, "file", "files"),
        started.elapsed().as_secs_f64()
    ));
}
