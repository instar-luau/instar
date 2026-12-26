use std::collections::HashSet;

use instar_syntax::File;
use vermis::tree::NodeKind;

use super::{blocks::PRIMITIVES, corrections::Corrections};

/// Turns the types that reference pages name into Luau.
pub(crate) struct Annotations<'text> {
    pub(crate) corrections: &'text Corrections,

    pub(crate) enumerations: HashSet<String>,

    /// Names that generated types may use.
    pub(crate) types: HashSet<String>,
}

impl Annotations<'_> {
    pub(crate) fn convert(&self, name: &str) -> String {
        let name = name.trim();

        if name.starts_with(['{', '(']) {
            return name.to_owned();
        }

        let argument = |generic| {
            name.strip_prefix(generic)
                .and_then(|rest| rest.strip_suffix('>'))
        };

        if let Some(element) = argument("Array<").or_else(|| argument("List<")) {
            format!("{{ {} }}", self.convert(element))
        } else if let Some(element) = argument("Tuple<") {
            format!("...{}", self.convert(element))
        } else if name.contains('|') {
            let options: Vec<_> = name.split('|').map(|option| self.convert(option)).collect();

            options.join(" | ")
        } else if let Some(inner) = name.strip_suffix('?') {
            optional(&self.convert(inner))
        } else if self.enumerations.contains(name) {
            format!("Enum.{name}")
        } else {
            self.corrections
                .annotation(name.strip_prefix("Datatype.").unwrap_or(name))
        }
    }

    /// Returns nothing for types that nothing declares.
    pub(crate) fn known(&self, name: &str) -> Option<String> {
        let annotation = self.convert(name);
        let file = File::new(format!("type Annotation = () -> ({annotation})"));
        let tree = file.tree();

        let is_known = file.errors().next().is_none()
            && tree.nodes().all(|node| match tree.node(node).kind() {
                NodeKind::TypeName {
                    namespace, name, ..
                } => {
                    let name = String::from_utf8_lossy(tree.text(name));

                    if namespace.is_some() {
                        self.enumerations.contains(&*name)
                    } else {
                        PRIMITIVES.contains(&&*name) || self.types.contains(&*name)
                    }
                }

                _ => true,
            });

        is_known.then_some(annotation)
    }
}

pub(crate) fn optional(annotation: &str) -> String {
    if annotation.ends_with('?') || annotation == "any" {
        annotation.to_owned()
    } else if annotation.contains('|') || annotation.contains("->") {
        format!("({annotation})?")
    } else {
        format!("{annotation}?")
    }
}
