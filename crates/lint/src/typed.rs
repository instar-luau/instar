use instar_syntax::{Error, File};

use super::{Finding, Options, Rule, suppression};

/// Warning of Luau, before settings and comments decide whether it counts.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Report {
    /// First byte in the file.
    pub start: usize,

    /// Byte after the last one.
    pub end: usize,

    /// Broken rule.
    pub rule: Rule,

    /// What is wrong.
    pub message: String,
}

/// Returns findings that Luau reported while it checked types, without those that [`check`] found.
///
/// [`check`]: crate::check
///
/// # Errors
/// An `-- instar-lint` comment is misplaced or names an unknown rule.
pub fn typed(
    file: &File,
    options: &Options,
    known: &[Finding],
    reports: impl IntoIterator<Item = Report>,
) -> Result<Vec<Finding>, Error> {
    if file.errors().len() > 0 {
        return Ok(Vec::new());
    }

    let is_known = |report: &Report| {
        known
            .iter()
            .any(|known| known.rule == report.rule && known.range.start == report.start)
    };

    let mut findings: Vec<_> = reports
        .into_iter()
        .filter(|report| options.severity(report.rule).is_some() && !is_known(report))
        .map(|report| Finding {
            rule: report.rule,
            range: report.start..report.end,
            message: report.message.into(),
            node: file.tree().root(),
        })
        .collect();

    suppression::apply(file, &mut findings)?;

    Ok(findings)
}
