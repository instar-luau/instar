use std::path::PathBuf;

use eyre::Result;
use instar_assets::Library;
use instar_project::Project;
use instar_types::{Checker, Kind, Monitor};

use crate::finding::{Finding, Place, Severity};

pub(crate) fn check(
    checker: &mut Checker,
    project: &Project,
    library: &Library,
    files: &[PathBuf],
    monitor: &Monitor,
) -> Result<Vec<Finding>> {
    let outcome = checker.check(project, library, files, monitor)?;

    let failures = outcome
        .failures
        .iter()
        .map(|failure| Ok(Finding::failure(failure)));

    let mistakes = outcome.findings.into_iter().map(|finding| {
        Ok(Finding {
            severity: Severity::Error,
            code: Some(match finding.kind {
                Kind::Syntax => "syntax".to_owned(),
                Kind::Luau(code) => code.to_string(),
            }),

            place: Some(Place {
                text: project.text(&finding.path)?,
                range: finding.range(),
                path: finding.path,
            }),

            message: finding.message,
        })
    });

    failures.chain(mistakes).collect()
}
