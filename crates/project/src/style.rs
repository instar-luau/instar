use std::cmp::Ordering;

use instar_syntax::{File, unwrap};
use vermis::tree::{NodeIndex, NodeKind};

use super::{
    modules::{arguments_of, is_global},
    settings::{Binding, Require},
};

/// How code imports modules.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Style {
    /// Keyword that declares an import.
    pub binding: Binding,

    /// How an import refers to a module.
    pub require: Require,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Tally {
    local: usize,
    constant: usize,
    string: usize,
    instance: usize,
}

impl Tally {
    pub(crate) fn new(file: &File) -> Self {
        let tree = file.tree();
        let mut tally = Self::default();

        for node in tree.nodes() {
            let (values, count) = match tree.node(node).kind() {
                NodeKind::Local { values, .. } => (values, &mut tally.local),
                NodeKind::Constant { values, .. } => (values, &mut tally.constant),
                _ => continue,
            };

            for value in tree.list(values) {
                let value = unwrap(tree, value.node);

                match tree.node(value).kind() {
                    NodeKind::Call { callee, arguments }
                        if is_global(tree, file.names(), callee, "require") =>
                    {
                        *count += 1;

                        let is_string = |node: &NodeIndex| {
                            matches!(tree.node(*node).kind(), NodeKind::String { .. })
                        };

                        if arguments_of(tree, arguments).first().is_some_and(is_string) {
                            tally.string += 1;
                        } else {
                            tally.instance += 1;
                        }

                        break;
                    }

                    NodeKind::MethodCall { method, .. } if tree.text(method) == b"GetService" => {
                        *count += 1;

                        break;
                    }

                    _ => {}
                }
            }
        }

        tally
    }

    pub(crate) fn add(self, other: Self) -> Self {
        Self {
            local: self.local + other.local,
            constant: self.constant + other.constant,
            string: self.string + other.string,
            instance: self.instance + other.instance,
        }
    }

    pub(crate) fn inferred(self) -> Inferred {
        Inferred {
            binding: prefer(
                (self.local, Binding::Local),
                (self.constant, Binding::Const),
            ),
            require: prefer(
                (self.string, Require::String),
                (self.instance, Require::Instance),
            ),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Inferred {
    pub(crate) binding: Option<Binding>,
    pub(crate) require: Option<Require>,
}

impl Inferred {
    pub(crate) fn style(self) -> Style {
        Style {
            binding: self.binding.unwrap_or(Binding::Local),
            require: self.require.unwrap_or(Require::String),
        }
    }
}

fn prefer<Choice>(left: (usize, Choice), right: (usize, Choice)) -> Option<Choice> {
    match left.0.cmp(&right.0) {
        Ordering::Less => Some(right.1),
        Ordering::Equal => None,
        Ordering::Greater => Some(left.1),
    }
}
