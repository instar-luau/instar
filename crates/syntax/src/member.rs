use std::{collections::HashMap, ops::Range};

use vermis::tree::{NodeIndex, NodeKind};

use super::{Access, File, string};

/// Place that names a member of a table, class, or table type, such as `size` in `box.size`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Member {
    /// Byte range of the name, without quotes.
    pub range: Range<usize>,

    /// What the code does with the member. Declarations write it.
    pub access: Access,
}

/// Lists the members that a file names, in no particular order.
///
/// Quoted names count if they are written without escapes.
#[must_use]
pub fn members(file: &File) -> Vec<Member> {
    let mut collector = Collector {
        file,
        changes: changes(file),
        members: Vec::new(),
    };

    for node in file.tree().nodes() {
        collector.visit(node);
    }

    collector.members
}

fn changes(file: &File) -> HashMap<usize, Access> {
    let tree = file.tree();
    let mut changes = HashMap::new();

    for node in tree.nodes() {
        match tree.node(node).kind() {
            NodeKind::Assignment { targets, .. } => {
                for target in tree.list(targets) {
                    changes.insert(target.node.get(), Access::Write);
                }
            }

            NodeKind::CompoundAssignment { target, .. } => {
                changes.insert(target.get(), Access::Update);
            }

            _ => {}
        }
    }

    changes
}

struct Collector<'file> {
    file: &'file File,

    changes: HashMap<usize, Access>,
    members: Vec<Member>,
}

impl Collector<'_> {
    fn add(&mut self, name: NodeIndex, access: Access) {
        let tree = self.file.tree();
        let mut range = self.file.node(name);

        match tree.node(name).kind() {
            NodeKind::Name { .. } => {}

            NodeKind::String { .. } => {
                let Some(value) = string(tree, name) else {
                    return;
                };

                let margin = range.len().saturating_sub(value.len()) / 2;
                range = range.start + margin..range.end - margin;

                if self.file.text().as_bytes().get(range.clone()) != Some(&*value) {
                    return;
                }
            }

            _ => return,
        }

        if !range.is_empty() {
            self.members.push(Member { range, access });
        }
    }

    fn visit(&mut self, node: NodeIndex) {
        let tree = self.file.tree();

        match tree.node(node).kind() {
            NodeKind::Field { name, .. } | NodeKind::Index { key: name, .. } => {
                let access = self.changes.get(&node.get()).copied();
                self.add(name, access.unwrap_or(Access::Read));
            }

            NodeKind::MethodCall { method, .. } => self.add(method, Access::Read),

            NodeKind::TableField { key: Some(key), .. } | NodeKind::TypeField { key, .. } => {
                self.add(key, Access::Write);
            }

            NodeKind::FunctionName { path, method, .. } => {
                let path = tree.list(path);

                for (index, part) in path.iter().enumerate().skip(1) {
                    let is_last = index + 1 == path.len() && method.is_none();

                    let access = if is_last { Access::Write } else { Access::Read };

                    self.add(part.node, access);
                }

                if let Some(method) = method {
                    self.add(method, Access::Write);
                }
            }

            NodeKind::Class { members, .. } => {
                for member in tree.list(members) {
                    self.declaration(member.node);
                }
            }

            _ => {}
        }
    }

    fn declaration(&mut self, member: NodeIndex) {
        let tree = self.file.tree();

        match tree.node(member).kind() {
            NodeKind::Property { binding, .. } => {
                if let NodeKind::Binding { name, .. } = tree.node(binding).kind() {
                    self.add(name, Access::Write);
                }
            }

            NodeKind::Function {
                name: Some(name), ..
            } => match tree.node(name).kind() {
                NodeKind::FunctionName { path, .. } => {
                    if let Some(first) = tree.list(path).first() {
                        self.add(first.node, Access::Write);
                    }
                }

                _ => self.add(name, Access::Write),
            },

            _ => {}
        }
    }
}
