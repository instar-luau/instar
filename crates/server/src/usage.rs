use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
};

use instar_project::Purpose;
use instar_syntax::{Access, File, Member, Target, ancestry, members};
use instar_types::{Aspect, Declaration};
use rayon::iter::{IntoParallelIterator as _, IntoParallelRefIterator as _, ParallelIterator as _};
use vermis::tree::NodeKind;

use super::{
    Result, Snapshot,
    subject::{Reach, Subject, resolve},
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Usage {
    pub(crate) path: PathBuf,
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) is_change: bool,
    pub(crate) is_declaration: bool,
}

impl Usage {
    fn new(
        path: &Path,
        range: Range<usize>,
        access: Access,
        declared: Option<&Declaration>,
    ) -> Self {
        Self {
            path: path.to_owned(),
            start: range.start,
            end: range.end,
            is_change: matches!(access, Access::Write | Access::Update),
            is_declaration: declared
                .is_some_and(|declared| declared.path == path && declared.range == range),
        }
    }

    pub(crate) fn range(&self) -> Range<usize> {
        self.start..self.end
    }
}

pub(crate) fn everywhere(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    subject: &Subject,
) -> Result<Vec<Usage>> {
    let Some(declaration) = subject
        .declaration
        .as_ref()
        .filter(|_| subject.reach != Reach::File)
    else {
        return within(snapshot, path, file, subject);
    };

    let name = subject.name.as_str();

    let files: Vec<_> = importers(snapshot, &declaration.path)?
        .into_iter()
        .chain([path.to_owned()])
        .collect::<HashSet<_>>()
        .into_par_iter()
        .filter(|path| {
            snapshot
                .project
                .text(path)
                .is_ok_and(|text| text.contains(name))
        })
        .map(|path| Ok((snapshot.project.file(&path)?, path)))
        .collect::<Result<_>>()?;

    if subject.reach == Reach::Everything {
        let is_needed = |path: &Path, file: &File| {
            !snapshot.is_library(path)
                && members(file)
                    .iter()
                    .any(|member| is_named(file, member, name))
        };

        snapshot.require(
            files
                .par_iter()
                .filter(|(file, path)| is_needed(path, file))
                .map(|(_, path)| path.clone())
                .collect::<Vec<_>>(),
        )?;
    }

    let mut usages = Vec::new();

    for (file, path) in &files {
        snapshot.proceed()?;
        usages.extend(within(snapshot, path, file, subject)?);
    }

    usages.sort_unstable();
    usages.dedup_by(|left, right| left.path == right.path && left.range() == right.range());

    Ok(usages)
}

pub(crate) fn within(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    subject: &Subject,
) -> Result<Vec<Usage>> {
    let tree = file.tree();
    let names = file.names();
    let declaration = subject.declaration.as_ref();
    let local = declaration.filter(|declaration| declaration.path == path);

    let target = local
        .and_then(|declaration| {
            names
                .bindings()
                .find(|(_, binding)| {
                    binding
                        .name
                        .is_some_and(|name| file.node(name) == declaration.range)
                })
                .map(|(index, _)| Target::Binding(index))
        })
        .or(subject.target.filter(|_| declaration.is_none()));

    let mut usages = Vec::new();

    if let Some(local) = local {
        usages.push(Usage::new(
            path,
            local.range.clone(),
            Access::Write,
            declaration,
        ));
    }

    if let Some(target) = target {
        usages.extend(
            names
                .uses(target)
                .iter()
                .map(|usage| Usage::new(path, file.node(usage.node), usage.access, declaration)),
        );
    }

    if declaration.is_none() && target.is_none() {
        usages.extend(alike(path, file, subject));
    }

    let Some(declaration) = declaration.filter(|_| subject.reach != Reach::File) else {
        usages.sort_unstable();
        usages.dedup_by(|left, right| left.range() == right.range());

        return Ok(usages);
    };

    for node in tree.nodes() {
        if let NodeKind::TypeName {
            namespace: Some(_),
            name,
            ..
        } = tree.node(node).kind()
            && tree.text(name) == subject.name.as_bytes()
            && resolve(snapshot, path, file, node)?.as_ref() == Some(declaration)
        {
            usages.push(Usage::new(
                path,
                file.node(name),
                Access::Inspect,
                Some(declaration),
            ));
        }
    }

    if subject.reach == Reach::Everything {
        let members: Vec<_> = members(file)
            .into_iter()
            .filter(|member| is_named(file, member, &subject.name))
            .collect();

        let offsets: Vec<_> = members.iter().map(|member| member.range.start).collect();
        let origins = snapshot.origins(path, &offsets, Aspect::Member, None)?;

        for (member, origin) in members.into_iter().zip(origins) {
            if origin.as_ref() == Some(declaration) {
                usages.push(Usage::new(
                    path,
                    member.range,
                    member.access,
                    Some(declaration),
                ));
            }
        }
    }

    usages.sort_unstable();
    usages.dedup_by(|left, right| left.range() == right.range());

    Ok(usages)
}

fn alike(path: &Path, file: &File, subject: &Subject) -> Vec<Usage> {
    let owner = |start| {
        let tree = file.tree();
        let nodes = ancestry(file, start);
        let parent = tree.node(*nodes.iter().rev().nth(1)?).kind();

        let (NodeKind::Field { receiver, .. } | NodeKind::MethodCall { receiver, .. }) = parent
        else {
            return None;
        };

        file.names().target(receiver)
    };

    let Some(target) = owner(subject.range.start) else {
        return Vec::new();
    };

    members(file)
        .into_iter()
        .filter(|member| {
            is_named(file, member, &subject.name) && owner(member.range.start) == Some(target)
        })
        .map(|member| Usage::new(path, member.range, member.access, None))
        .collect()
}

fn is_named(file: &File, member: &Member, name: &str) -> bool {
    file.text()[member.range.clone()] == *name
}

pub(crate) fn importers(snapshot: &Snapshot, path: &Path) -> Result<HashSet<PathBuf>> {
    let project = &snapshot.project;
    let is_library = snapshot.is_library(path);

    let purpose = if is_library {
        Purpose::Check
    } else {
        Purpose::Index
    };

    let mut files: HashSet<_> = project.select(&[], purpose)?.into_iter().collect();
    files.extend(snapshot.documents.keys().cloned());

    if is_library {
        files.insert(path.to_owned());

        return Ok(files);
    }

    let imports: Vec<_> = files
        .into_par_iter()
        .map(|file| {
            snapshot.proceed()?;
            let mut targets = HashSet::new();

            for module in project.modules(&file)? {
                for import in project.imports(&module, &snapshot.library)? {
                    targets.extend(import.module.map(|module| module.path));
                }
            }

            Ok((file, targets))
        })
        .collect::<Result<_>>()?;

    let mut importers: HashMap<&Path, Vec<&Path>> = HashMap::new();

    for (file, targets) in &imports {
        for target in targets {
            importers.entry(target).or_default().push(file);
        }
    }

    let mut found = HashSet::from([path.to_owned()]);
    let mut pending = vec![path];

    while let Some(path) = pending.pop() {
        for importer in importers.get(path).into_iter().flatten() {
            if found.insert((*importer).to_owned()) {
                pending.push(importer);
            }
        }
    }

    Ok(found)
}
