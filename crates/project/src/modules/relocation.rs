use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use instar_syntax::{Edit, File, is_name, quoted};
use vermis::tree::{NodeIndex, NodeKind};

use super::{
    Classes, Module,
    reference::{Reference, Route, Step, arguments_of},
};

use crate::{Error, Project};

/// Changes that keep imports working when files move.
#[derive(Clone, Debug, Default)]
pub struct Relocation {
    /// Edits of each file, at its path before the move.
    pub edits: BTreeMap<PathBuf, Vec<Edit>>,

    /// Files with imports that nothing equivalent can replace.
    pub failures: BTreeSet<PathBuf>,
}

pub(crate) struct Relocator<'project> {
    pub(crate) before: &'project Project,
    pub(crate) after: &'project Project,
    pub(crate) classes: &'project (dyn Classes + Sync),
}

impl Relocator<'_> {
    pub(crate) fn file(&self, path: &Path) -> Result<(Vec<Edit>, bool), Error> {
        let references = self.before.references(path)?;
        let mut edits = Vec::new();
        let mut is_incomplete = false;

        if references.is_empty() {
            return Ok((edits, is_incomplete));
        }

        let file = self.before.file(path)?;
        let place = self.after.place(path);
        let old = self.before.modules(path)?;
        let new = self.after.modules(&place)?;
        let routes = OnceCell::new();

        for reference in references.iter() {
            let expected: BTreeSet<_> = self
                .targets(self.before, &old, reference)?
                .into_iter()
                .map(|target| target.map(|target| self.after.place(&target).into_owned()))
                .collect();

            let known: Vec<_> = expected.iter().flatten().collect();

            if known.is_empty() || self.targets(self.after, &new, reference)? == expected {
                continue;
            }

            let [target] = *known else {
                is_incomplete = true;

                continue;
            };

            if let Some((edit, reference)) = renamed(&file, reference, target)
                && self
                    .targets(self.after, &new, &reference)?
                    .iter()
                    .all(|found| found.as_ref() == Some(target))
            {
                edits.push(edit);

                continue;
            }

            let routes = if let Some(routes) = routes.get() {
                routes
            } else {
                let found = self.after.routes(&place)?;

                routes.get_or_init(|| found)
            };

            let replacement = match reference.route {
                Some(Route::Path(_)) => routes
                    .path(target)?
                    .map(|path| quote(&file, reference.node, &path)),

                Some(Route::Instance(_)) => routes
                    .expression(target, self.classes)
                    .filter(|expression| !is_shadowed(&file, expression)),

                None => None,
            };

            match replacement {
                Some(replacement) => edits.push(Edit {
                    range: reference.range.clone(),
                    replacement,
                }),

                None => is_incomplete = true,
            }
        }

        Ok((edits, is_incomplete))
    }

    fn targets(
        &self,
        project: &Project,
        modules: &[Module],
        reference: &Reference,
    ) -> Result<BTreeSet<Option<PathBuf>>, Error> {
        modules
            .iter()
            .map(|module| {
                let import = project
                    .navigator()
                    .import(module, reference, self.classes)?;

                Ok(import.module.map(|module| module.path))
            })
            .collect()
    }
}

fn renamed(file: &File, reference: &Reference, target: &Path) -> Option<(Edit, Reference)> {
    let tree = file.tree();

    let name = match target.file_stem()?.to_str()? {
        "init" => target.parent()?.file_name()?.to_str()?,
        name => name,
    };

    let mut route = reference.route.clone()?;

    let (node, replacement) = match (tree.node(reference.node).kind(), &mut route) {
        (NodeKind::String { .. }, Route::Path(path)) => {
            let (start, _) = path.rsplit_once('/')?;

            *path = format!("{start}/{name}");

            (reference.node, quote(file, reference.node, path))
        }

        (kind, Route::Instance(steps)) => {
            let (Step::Member(last) | Step::Child(last) | Step::Descendant(last)) =
                steps.last_mut()?
            else {
                return None;
            };

            name.clone_into(last);

            match kind {
                NodeKind::Field { name: node, .. } if is_name(name) => (node, name.to_owned()),
                NodeKind::Index { key, .. } => (key, quote(file, key, name)),

                NodeKind::MethodCall { arguments, .. } => {
                    let argument = *arguments_of(tree, arguments).first()?;

                    (argument, quote(file, argument, name))
                }

                _ => return None,
            }
        }

        _ => return None,
    };

    Some((
        Edit {
            range: file.node(node),
            replacement,
        },
        Reference {
            route: Some(route),
            ..reference.clone()
        },
    ))
}

fn quote(file: &File, node: NodeIndex, text: &str) -> String {
    if file.text()[file.node(node)].starts_with('\'') && !text.contains(['\'', '\\']) {
        return format!("'{text}'");
    }

    quoted(text)
}

fn is_shadowed(file: &File, expression: &str) -> bool {
    let root = expression
        .split(['.', ':'])
        .next()
        .unwrap_or_default()
        .as_bytes();

    file.names().bindings().any(|(_, binding)| {
        binding
            .name
            .is_some_and(|name| file.tree().text(name) == root)
    })
}
