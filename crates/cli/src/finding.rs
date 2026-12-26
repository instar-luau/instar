use std::{
    error,
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use instar_lint::Options;
use instar_project::{Origin, Problem, Project, causes};
use instar_syntax::{Error, File};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Severity {
    Failure,

    Error,

    Warning,

    Information,
    Hint,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Place {
    pub(crate) path: PathBuf,
    pub(crate) text: Arc<str>,
    pub(crate) range: Range<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Finding {
    pub(crate) severity: Severity,
    pub(crate) code: Option<String>,
    pub(crate) message: String,
    pub(crate) place: Option<Place>,
}

impl Finding {
    pub(crate) fn failure(error: &(dyn error::Error + 'static)) -> Self {
        Self {
            severity: Severity::Failure,
            code: None,
            message: causes(error),
            place: None,
        }
    }

    pub(crate) fn mistake(file: &File, path: &Path, code: &str, error: Error) -> Self {
        Self {
            severity: Severity::Error,
            code: Some(code.to_owned()),
            message: error.message.into_owned(),
            place: Some(Place {
                path: path.to_owned(),
                text: Arc::clone(file.text()),
                range: error.range,
            }),
        }
    }

    pub(crate) fn syntax(file: &File, path: &Path) -> Vec<Self> {
        file.errors()
            .map(|error| Self::mistake(file, path, "syntax", error))
            .collect()
    }

    pub(crate) fn warning(
        file: &File,
        path: &Path,
        options: &Options,
        finding: instar_lint::Finding,
    ) -> Option<Self> {
        Some(Self {
            severity: match options.severity(finding.rule)? {
                instar_lint::Severity::Error => Severity::Error,
                instar_lint::Severity::Warning => Severity::Warning,
                instar_lint::Severity::Information => Severity::Information,
                instar_lint::Severity::Hint => Severity::Hint,
            },
            code: Some(finding.rule.name().to_owned()),
            message: finding.message.into_owned(),
            place: Some(Place {
                path: path.to_owned(),
                text: Arc::clone(file.text()),
                range: finding.range,
            }),
        })
    }

    pub(crate) fn problem(project: &Project, problem: Problem) -> Self {
        let (severity, code) = match problem.origin {
            Origin::Settings => (Severity::Failure, "settings"),
            Origin::Luau => (Severity::Error, "settings"),
            Origin::Instances => (Severity::Warning, "instances"),
            Origin::Declarations => (Severity::Error, "syntax"),
        };

        let mut message = problem.message;

        let place = problem.path.and_then(|path| {
            let Ok(text) = project.contents(&path) else {
                message = format!("`{}`: {message}", path.display());

                return None;
            };

            Some(Place {
                path,
                text,
                range: problem.range,
            })
        });

        Self {
            severity,
            code: Some(code.to_owned()),
            message,
            place,
        }
    }

    pub(crate) fn path(&self) -> Option<&Path> {
        self.place.as_ref().map(|place| place.path.as_path())
    }
}
