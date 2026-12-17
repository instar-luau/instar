use std::{ops::Range, str};

use vermis::{
    token::TokenKind,
    tree::{NodeKind, Tree},
};

use crate::{
    lint::{Edit, Error, Finding, Fix, catalog::RULES},
    settings::check::Mode,
    syntax::prefix,
};

struct Directive<'source> {
    range: Range<usize>,
    rules: Vec<&'source str>,
}

pub(super) fn mode(tree: &Tree<'_>) -> Option<Mode> {
    tree.tokens
        .iter()
        .filter(|token| token.kind != TokenKind::Whitespace)
        .take_while(|token| matches!(token.kind, TokenKind::Comment | TokenKind::BlockComment))
        .find_map(|token| match token.bytes(tree.source) {
            b"--!strict" => Some(Mode::Strict),
            b"--!nonstrict" => Some(Mode::NonStrict),
            b"--!nocheck" => Some(Mode::NoCheck),
            _ => None,
        })
}

pub(super) fn suppress(
    source: &str,
    tree: &Tree<'_>,
    findings: &mut Vec<Finding>,
) -> Result<(), Error> {
    if !source.contains("instar-lint")
        && !source.contains("instar-ignore")
        && !source.contains("!nolint")
    {
        return Ok(());
    }

    let mut statements = Vec::new();

    for node in &tree.nodes {
        if let NodeKind::Block {
            statements: entries,
        } = &node.kind
        {
            statements.extend(
                tree.list(entries)
                    .iter()
                    .map(|entry| tree.node(entry.node).span),
            );
        }
    }

    statements.sort_by_key(|span| (span.start, span.end));
    let mut directives = Vec::new();
    let mut region: Option<Directive<'_>> = None;
    let mut is_leading = true;

    for token in &tree.tokens {
        if matches!(token.kind, TokenKind::Whitespace | TokenKind::EndOfFile) {
            continue;
        }

        if !matches!(token.kind, TokenKind::Comment | TokenKind::BlockComment) {
            is_leading = false;
            continue;
        }

        let text = str::from_utf8(token.bytes(tree.source)).map_err(|error| Error {
            range: token.span.start..token.span.end,
            message: error.to_string(),
        })?;

        let body = text.trim_start_matches('-').trim();
        let location = token.span.start..token.span.end;

        let invalid = |message: &str| Error {
            range: location.clone(),
            message: message.to_owned(),
        };

        let following = || {
            statements
                .get(statements.partition_point(|span| span.start < token.span.end))
                .map(|span| span.start..span.end)
                .ok_or_else(|| invalid("This lint directive must be followed by a statement."))
        };

        let mut is_luau = false;

        let (range, names, is_opening) = if let Some(command) = body.strip_prefix("instar-lint") {
            let words: Vec<_> = command.split_whitespace().collect();

            match words.as_slice() {
                ["off", rules @ ..] => {
                    if region.is_some() {
                        return Err(invalid("An `instar-lint off` region is already open."));
                    }

                    (location.clone(), rules.join(" "), true)
                }

                ["on"] => {
                    let mut directive = region.take().ok_or_else(|| {
                        invalid("`instar-lint on` has no matching `instar-lint off`.")
                    })?;

                    directive.range.end = location.end;
                    directives.push(directive);
                    continue;
                }

                ["ignore", "all", rules @ ..] => (0..source.len(), rules.join(" "), false),
                ["ignore", rules @ ..] => (following()?, rules.join(" "), false),

                _ => {
                    return Err(invalid(
                        "Expected `ignore`, `off` or `on` after `instar-lint`.",
                    ));
                }
            }
        } else if let Some(names) = body.strip_prefix("instar-ignore") {
            (following()?, names.to_owned(), false)
        } else if let Some(names) = body
            .strip_prefix("!nolint")
            .filter(|names| is_leading && names.chars().next().is_none_or(char::is_whitespace))
        {
            is_luau = true;

            (0..source.len(), names.to_owned(), false)
        } else {
            continue;
        };

        let mut rules = Vec::new();

        for name in rule_names(&names) {
            match RULES.iter().find(|(rule, _)| *rule == name) {
                Some((name, _)) => rules.push(*name),
                None if is_luau => {}
                None => return Err(invalid(&format!("Lint rule `{name}` is not recognized."))),
            }
        }

        if rules.is_empty() && rule_names(&names).next().is_some() {
            continue;
        }

        let directive = Directive { range, rules };

        if is_opening {
            region = Some(directive);
        } else {
            directives.push(directive);
        }
    }

    if let Some(region) = region {
        return Err(Error {
            range: region.range,
            message: "This `instar-lint off` region has no matching `instar-lint on`.".to_owned(),
        });
    }

    findings.retain(|finding| {
        !directives.iter().any(|directive| {
            directive.range.start <= finding.range.start
                && finding.range.start < directive.range.end
                && (directive.rules.is_empty() || directive.rules.contains(&finding.rule.as_str()))
        })
    });

    Ok(())
}

/// Suppress the finding on the innermost enclosing statement that starts a line.
#[must_use]
pub fn suppression(source: &str, finding: &Finding) -> Option<Fix> {
    let prefix = prefix(source);
    let text = &source[prefix..];
    let tree = vermis::parse(text.as_bytes());
    let offset = finding.range.start.checked_sub(prefix)?;
    let rule = &finding.rule;
    let line_start = |offset: usize| text[..offset].rfind('\n').map_or(0, |index| index + 1);

    let start = tree
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            NodeKind::Block { statements } => Some(statements),
            _ => None,
        })
        .flat_map(|statements| tree.list(statements))
        .map(|entry| tree.node(entry.node).span)
        .filter(|span| {
            span.start <= offset
                && offset < span.end
                && text[line_start(span.start)..span.start].trim().is_empty()
        })
        .map(|span| span.start)
        .max()?;

    let line = line_start(start);
    let indentation = &text[line..start];

    let previous = line
        .checked_sub(1)
        .map(|end| (line_start(end), end))
        .and_then(|(start, end)| {
            let comment = text[start..end].trim_end_matches('\r').trim_end();

            comment
                .trim_start()
                .strip_prefix("--")
                .map(|body| body.trim_start_matches('-').trim())
                .and_then(|body| body.strip_prefix("instar-lint ignore "))
                .filter(|names| !names.trim_start().starts_with("all"))
                .map(|_| start + comment.len())
        });

    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };

    let edit = previous.map_or_else(
        || Edit {
            range: prefix + line..prefix + line,
            expected: String::new(),
            replacement: format!("{indentation}-- instar-lint ignore {rule}{ending}"),
        },
        |end| Edit {
            range: prefix + end..prefix + end,
            expected: String::new(),
            replacement: format!(" {rule}"),
        },
    );

    Some(Fix {
        title: format!("Disable `{rule}` for this statement"),
        edits: vec![edit],
        is_safe: false,
    })
}

pub(super) fn rule_names(names: &str) -> impl Iterator<Item = &str> {
    names
        .split(|character: char| character.is_whitespace() || character == ',')
        .filter(|name| !name.is_empty())
}
