use instar_syntax::{Edit, Error, File, Tool, regions};
use vermis::tree::NodeKind;

use super::{Finding, Fix, Rule};

pub(crate) fn apply(file: &File, findings: &mut Vec<Finding>) -> Result<(), Error> {
    for header in file.headers() {
        let Some(names) = header.strip_prefix("nolint") else {
            continue;
        };

        if names.is_empty() {
            findings.clear();
        } else if names.starts_with(char::is_whitespace) {
            findings.retain(|finding| !luau(names).any(|rule| rule == Some(finding.rule)));
        }
    }

    for region in regions(file, Tool::Lint)? {
        let rules = region
            .rules
            .iter()
            .map(|range| {
                Rule::named(&file.text()[range.clone()]).map_err(|message| Error {
                    range: range.clone(),
                    message: message.into(),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;

        findings.retain(|finding| {
            !region.range.contains(&finding.range.start)
                || !(rules.is_empty() || rules.contains(&finding.rule))
        });
    }

    Ok(())
}

pub(crate) fn luau(names: &str) -> impl Iterator<Item = Option<Rule>> {
    names
        .split(|character: char| character == ',' || character.is_whitespace())
        .filter(|name| !name.is_empty())
        .map(|name| {
            Rule::ALL
                .iter()
                .copied()
                .find(|rule| rule.luau().contains(&name) || rule.name() == name)
        })
}

/// Returns a comment that silences a finding in the statement around it.
///
/// The finding has to come from the same file.
#[must_use]
pub fn suppress(file: &File, finding: &Finding) -> Option<Fix> {
    let tree = file.tree();
    let text = file.text();
    let rule = finding.rule.name();

    let line = |offset: usize| {
        text[..offset]
            .rfind('\n')
            .map_or(file.start(), |end| end + 1)
    };

    let statement = tree
        .nodes()
        .filter_map(|node| match tree.node(node).kind() {
            NodeKind::Block { statements } => Some(statements),
            _ => None,
        })
        .flat_map(|statements| tree.list(statements))
        .map(|entry| file.node(entry.node))
        .filter(|range| {
            range.contains(&finding.range.start)
                && text[line(range.start)..range.start].trim().is_empty()
        })
        .max_by_key(|range| range.start)?;

    let known = regions(file, Tool::Lint)
        .ok()?
        .into_iter()
        .rfind(|region| region.range == statement && !region.rules.is_empty());

    let edit = if let Some(region) = known {
        let end = region.comment.start + text[region.comment].trim_end().len();

        Edit {
            range: end..end,
            replacement: format!(" {rule}"),
        }
    } else {
        let start = line(statement.start);
        let indentation = &text[start..statement.start];

        let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };

        Edit {
            range: start..start,
            replacement: format!("{indentation}-- instar-lint ignore {rule}{ending}"),
        }
    };

    Some(Fix {
        title: format!("Disable `{rule}` for this statement"),
        edits: vec![edit],
        is_safe: false,
    })
}
