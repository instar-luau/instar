use std::{path::PathBuf, sync::Arc};

use crate::{
    arguments::Operation,
    finding::{Finding, Severity},
};

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Change {
    pub(crate) path: PathBuf,
    pub(crate) before: Arc<str>,
    pub(crate) after: String,
}

impl Change {
    pub(crate) fn is_effective(&self) -> bool {
        *self.before != *self.after
    }
}

#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Report {
    pub(crate) files: Vec<PathBuf>,

    pub(crate) findings: Vec<Finding>,
    pub(crate) changes: Vec<Change>,
}

impl Report {
    pub(crate) fn new(
        files: Vec<PathBuf>,
        mut findings: Vec<Finding>,
        changes: Vec<Change>,
    ) -> Self {
        findings.sort_by(|left, right| {
            let key = |finding: &'_ Finding| {
                finding
                    .place
                    .as_ref()
                    .map(|place| (place.range.start, place.range.end))
            };

            left.path()
                .cmp(&right.path())
                .then_with(|| key(left).cmp(&key(right)))
                .then_with(|| left.code.cmp(&right.code))
                .then_with(|| left.message.cmp(&right.message))
        });

        findings.dedup();

        Self {
            files,
            findings,
            changes,
        }
    }

    pub(crate) fn count(&self, severity: Severity) -> usize {
        self.findings
            .iter()
            .filter(|finding| finding.severity == severity)
            .count()
    }

    pub(crate) fn changed(&self) -> usize {
        self.changes
            .iter()
            .filter(|change| change.is_effective())
            .count()
    }

    pub(crate) fn status(&self, operation: &Operation) -> u8 {
        if self.count(Severity::Failure) > 0 {
            return 2;
        }

        let is_over_limit = matches!(operation, Operation::Lint(lint)
            if lint
                .warning_limit
                .is_some_and(|limit| self.count(Severity::Warning) > limit));

        let is_unformatted = operation.should_list() && self.changed() > 0;

        u8::from(self.count(Severity::Error) > 0 || is_over_limit || is_unformatted)
    }
}
