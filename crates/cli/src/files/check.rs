use std::path::{Path, PathBuf};

use eyre::Result;
use instar_assets::Library;
use instar_lint::{Report, typed};
use instar_project::{Project, Purpose};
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

    let mut findings: Vec<_> = outcome
        .failures
        .iter()
        .map(|failure| Finding::failure(failure))
        .collect();

    for finding in outcome.findings {
        findings.push(Finding {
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
        });
    }

    for (path, reports) in outcome.warnings {
        if project.is_selected(&path, Purpose::Lint)? {
            findings.extend(warnings(project, library, &path, reports)?);
        }
    }

    Ok(findings)
}

fn warnings(
    project: &Project,
    library: &Library,
    path: &Path,
    reports: impl IntoIterator<Item = Report>,
) -> Result<Vec<Finding>> {
    let settings = project.settings(path)?;
    let names = library.names(project, path)?;
    let file = project.file(path)?;

    let found = instar_lint::check(&file, &settings.lint, &names.symbols)
        .and_then(|known| typed(&file, &settings.lint, &known, reports));

    Ok(match found {
        Ok(found) => found
            .into_iter()
            .filter_map(|finding| Finding::warning(&file, path, &settings.lint, finding))
            .collect(),

        Err(error) => vec![Finding::mistake(&file, path, "lint", error)],
    })
}
