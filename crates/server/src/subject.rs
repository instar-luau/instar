use std::{
    ops::Range,
    path::{Path, PathBuf},
};

use instar_syntax::{Binding, BindingKind, File, Space, Target, ancestry, members, unwrap};
use instar_types::{Aspect, Declaration};
use vermis::tree::{NodeIndex, NodeKind};

use super::{Result, Snapshot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Reach {
    File,
    Types,
    Everything,
}

pub(crate) struct Subject {
    pub(crate) name: String,
    pub(crate) range: Range<usize>,
    pub(crate) target: Option<Target>,
    pub(crate) declaration: Option<Declaration>,
    pub(crate) reach: Reach,
}

pub(crate) fn find(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    offset: usize,
) -> Result<Option<Subject>> {
    let tree = file.tree();
    let names = file.names();
    let nodes = ancestry(file, offset);

    let subject = |range: Range<usize>, target, declaration, reach| {
        Some(Subject {
            name: file.text()[range.clone()].to_owned(),
            range,
            target,
            declaration,
            reach,
        })
    };

    if let Some(node) = nodes.last().copied()
        && matches!(tree.node(node).kind(), NodeKind::Name { .. })
    {
        let target = names.target(node);

        if let Some(Target::Binding(index)) = target {
            let binding = names.binding(index);

            let declaration = binding.name.map(|name| Declaration {
                path: path.to_owned(),
                range: file.node(name),
            });

            return Ok(subject(
                file.node(node),
                target,
                declaration,
                reach(binding),
            ));
        }

        if target.is_some() {
            return Ok(subject(file.node(node), target, None, Reach::File));
        }

        if let Some(parent) = nodes.iter().rev().nth(1)
            && let NodeKind::TypeName { name, .. } = tree.node(*parent).kind()
            && name == node
        {
            let declaration = resolve(snapshot, path, file, *parent)?;

            return Ok(subject(file.node(node), None, declaration, Reach::Types));
        }
    }

    let Some(member) = members(file)
        .into_iter()
        .find(|member| member.range.contains(&offset))
    else {
        return Ok(None);
    };

    let declaration = snapshot
        .origins(path, &[member.range.start], Aspect::Member, None)?
        .pop()
        .flatten();

    Ok(subject(member.range, None, declaration, Reach::Everything))
}

fn reach(binding: &Binding) -> Reach {
    if !binding.is_exported {
        Reach::File
    } else if binding.kind.space() == Space::Type {
        Reach::Types
    } else {
        Reach::Everything
    }
}

pub(crate) fn resolve(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    node: NodeIndex,
) -> Result<Option<Declaration>> {
    let tree = file.tree();
    let names = file.names();

    let (module, name) = match tree.node(node).kind() {
        NodeKind::Name { .. } => (None, node),
        NodeKind::Field { receiver, name, .. } => (Some(unwrap(tree, receiver)), name),

        NodeKind::TypeName {
            namespace, name, ..
        } => (namespace, name),

        _ => return Ok(None),
    };

    let binding = |node| match names.target(node) {
        Some(Target::Binding(index)) => Some(names.binding(index)),
        _ => None,
    };

    let Some(module) = module else {
        return Ok(binding(name).and_then(|binding| {
            Some(Declaration {
                path: path.to_owned(),
                range: file.node(binding.name?),
            })
        }));
    };

    let Some(import) = binding(module) else {
        return Ok(None);
    };

    let Some(module) = imported(snapshot, path, file, import)? else {
        return Ok(None);
    };

    let source = snapshot.project.file(&module)?;
    let range = exported(&source, tree.text(name));

    Ok(range.map(|range| Declaration {
        path: module,
        range,
    }))
}

fn imported(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    binding: &Binding,
) -> Result<Option<PathBuf>> {
    let Some(value) = binding.value.map(|value| unwrap(file.tree(), value)) else {
        return Ok(None);
    };

    if !matches!(file.tree().node(value).kind(), NodeKind::Call { .. }) {
        return Ok(None);
    }

    let call = file.node(value);

    for module in snapshot.project.modules(path)? {
        for import in snapshot.project.imports(&module, &snapshot.library)? {
            if call.start <= import.range.start
                && import.range.end <= call.end
                && let Some(module) = import.module
            {
                return Ok(Some(module.path));
            }
        }
    }

    Ok(None)
}

fn exported(file: &File, name: &[u8]) -> Option<Range<usize>> {
    file.names()
        .bindings()
        .filter(|(_, binding)| {
            binding.is_exported
                && (binding.kind.space() == Space::Type || binding.kind == BindingKind::Class)
        })
        .filter_map(|(_, binding)| binding.name)
        .find(|node| file.tree().text(*node) == name)
        .map(|node| file.node(node))
}
