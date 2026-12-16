use std::ops::Range;

use vermis::tree::{NodeKind, Tree};

pub(crate) fn prefix(source: &str) -> usize {
    let mark = usize::from(source.starts_with('\u{feff}')) * 3;
    let rest = &source[mark..];

    if rest.starts_with("#!") {
        mark + rest.find('\n').map_or(rest.len(), |index| index + 1)
    } else {
        mark
    }
}

pub(crate) fn parse<Failure>(
    source: &[u8],
    invalid: impl FnOnce(Range<usize>, Option<&'static str>) -> Failure,
) -> Result<Tree<'_>, Failure> {
    let tree = vermis::parse(source);

    if let Some(diagnostic) = tree.diagnostics.first() {
        return Err(invalid(
            diagnostic.span.start..diagnostic.span.end,
            Some(diagnostic.message),
        ));
    }

    if let Some(node) = tree
        .nodes
        .iter()
        .find(|node| matches!(node.kind, NodeKind::Error | NodeKind::Missing { .. }))
    {
        return Err(invalid(node.span.start..node.span.end, None));
    }

    Ok(tree)
}
