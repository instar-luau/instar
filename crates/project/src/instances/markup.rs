use roxmltree::Document;

use super::node::Node;

pub(crate) fn parse(source: &str) -> Result<Node, String> {
    let document = Document::parse(source).map_err(|error| error.to_string())?;
    let mut roots = items(document.root_element());

    let (Some(root), None) = (roots.next(), roots.next()) else {
        return Err("Models need exactly one top-level instance.".to_owned());
    };

    node(root).ok_or_else(|| "An instance has no class.".to_owned())
}

fn items<'tree, 'source>(
    parent: roxmltree::Node<'tree, 'source>,
) -> impl Iterator<Item = roxmltree::Node<'tree, 'source>> {
    parent.children().filter(|child| child.has_tag_name("Item"))
}

fn node(item: roxmltree::Node<'_, '_>) -> Option<Node> {
    let class = item.attribute("class")?;

    let name = item
        .children()
        .find(|child| child.has_tag_name("Properties"))
        .and_then(|properties| {
            properties.children().find(|property| {
                property.has_tag_name("string") && property.attribute("name") == Some("Name")
            })
        })
        .map_or(class, |name| name.text().unwrap_or_default());

    let mut parent = Node {
        name: name.to_owned(),
        class: class.to_owned(),
        ..Node::default()
    };

    for child in items(item) {
        parent.children.push(node(child)?);
    }

    Some(parent)
}
