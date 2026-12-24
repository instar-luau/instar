use vermis::tree::NodeIndex;

use super::File;

/// Returns the nodes around an offset, from the root to the smallest one.
///
/// Between two nodes that touch, the later one counts, unless only the earlier one is a name.
#[must_use]
pub fn ancestry(file: &File, offset: usize) -> Vec<NodeIndex> {
    let tree = file.tree();
    let mut nodes = vec![tree.root()];

    let Some(offset) = offset.checked_sub(file.start()) else {
        return nodes;
    };

    while let Some(node) = nodes.last() {
        let mut found = None;

        for child in tree.node(*node).children() {
            let span = tree.node(child).span();

            if span.start <= offset && offset < span.end {
                found = Some(child);

                break;
            }

            if span.end == offset && !span.is_empty() {
                found = Some(child);
            }
        }

        let Some(found) = found else {
            break;
        };

        nodes.push(found);
    }

    nodes
}
