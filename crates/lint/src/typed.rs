use std::ops::Range;

use instar_syntax::{Error, File};

use super::{Finding, Options, Rule, Symbols, check, suppression};

/// Returns findings that Luau reported while it checked types, without those of [`check`].
///
/// # Errors
/// An `-- instar-lint` comment is misplaced or names an unknown rule.
pub fn typed(
    file: &File,
    options: &Options,
    symbols: &Symbols,
    reports: impl IntoIterator<Item = (Rule, Range<usize>, String)>,
) -> Result<Vec<Finding>, Error> {
    let mut findings: Vec<_> = reports
        .into_iter()
        .filter(|(rule, ..)| options.severity(*rule).is_some())
        .map(|(rule, range, message)| Finding {
            rule,
            range,
            message: message.into(),
            node: file.tree().root(),
        })
        .collect();

    if findings.is_empty() || file.errors().len() > 0 {
        return Ok(Vec::new());
    }

    let known = check(file, options, symbols)?;

    findings.retain(|finding| {
        !known
            .iter()
            .any(|known| known.rule == finding.rule && known.range.start == finding.range.start)
    });

    suppression::apply(file, &mut findings)?;

    Ok(findings)
}
