use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use eyre::Result;
use instar_assets::Library;
use instar_lint::{Rule, typed};
use instar_project::{Project, Purpose};
use instar_types::{Checker, Kind, Monitor};

use crate::finding::{Finding, Place, Severity};

type Reports = Vec<(Rule, std::ops::Range<usize>, String)>;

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

    let mut warnings: BTreeMap<PathBuf, Reports> = BTreeMap::new();

    for finding in outcome.findings {
        let range = finding.range();

        let code = match finding.kind {
            Kind::Syntax => "syntax".to_owned(),
            Kind::Luau(code) => code.to_string(),

            Kind::Lint(rule) => {
                warnings
                    .entry(finding.path)
                    .or_default()
                    .push((rule, range, finding.message));

                continue;
            }
        };

        findings.push(Finding {
            severity: Severity::Error,
            code: Some(code),
            place: Some(Place {
                text: project.text(&finding.path)?,
                range,
                path: finding.path,
            }),
            message: finding.message,
        });
    }

    for (path, reports) in warnings {
        findings.extend(lint(project, library, &path, reports)?);
    }

    Ok(findings)
}

fn lint(
    project: &Project,
    library: &Library,
    path: &Path,
    reports: Reports,
) -> Result<Vec<Finding>> {
    if !project.is_selected(path, Purpose::Lint)? {
        return Ok(Vec::new());
    }

    let settings = project.settings(path)?;
    let names = library.names(project, path)?;
    let file = project.file(path)?;

    Ok(
        match typed(&file, &settings.lint, &names.symbols, reports) {
            Ok(found) => found
                .into_iter()
                .filter_map(|finding| Finding::warning(&file, path, &settings.lint, finding))
                .collect(),

            Err(error) => vec![Finding::mistake(&file, path, "lint", error)],
        },
    )
}
