use std::{ops::Range, path::Path};

use gen_lsp_types::{
    TypeHierarchyItem, TypeHierarchyPrepareParams, TypeHierarchySubtypesParams,
    TypeHierarchySupertypesParams,
};

use instar_syntax::{File, Symbol, SymbolKind, outline};
use instar_types::{Aspect, Declaration};
use rayon::iter::{IntoParallelIterator as _, ParallelIterator as _};
use vermis::tree::{NodeIndex, NodeKind};

use super::{
    Result, Snapshot,
    navigation::declarations,
    subject,
    symbols::{enclosing, kind},
    usage::importers,
};

struct Class {
    name: Range<usize>,
    superclass: Option<NodeIndex>,
}

pub(crate) fn prepare(
    snapshot: &Snapshot,
    parameters: &TypeHierarchyPrepareParams,
) -> Result<Option<Vec<TypeHierarchyItem>>> {
    let place = &parameters.text_document_position_params;
    let path = snapshot.path(&place.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let offset = snapshot.anchor(&file, place.position);
    let mut found = declarations(snapshot, &path, &file, offset)?;

    found.extend(
        snapshot
            .origins(&path, &[offset], Aspect::Type, None)?
            .into_iter()
            .flatten(),
    );

    let items = items(snapshot, &found)?;

    Ok((!items.is_empty()).then_some(items))
}

pub(crate) fn supertypes(
    snapshot: &Snapshot,
    parameters: &TypeHierarchySupertypesParams,
) -> Result<Option<Vec<TypeHierarchyItem>>> {
    let path = snapshot.path(&parameters.item.uri)?;
    let file = snapshot.project.file(&path)?;
    let selection = snapshot.bytes(&file, parameters.item.selection_range);

    let superclass = classes(&file)
        .into_iter()
        .find(|class| class.name == selection)
        .and_then(|class| class.superclass);

    let Some(superclass) = superclass else {
        return Ok(Some(Vec::new()));
    };

    let found = parent(snapshot, &path, &file, superclass)?;

    items(snapshot, found.as_slice()).map(Some)
}

pub(crate) fn subtypes(
    snapshot: &Snapshot,
    parameters: &TypeHierarchySubtypesParams,
) -> Result<Option<Vec<TypeHierarchyItem>>> {
    let path = snapshot.path(&parameters.item.uri)?;
    let file = snapshot.project.file(&path)?;

    let class = Declaration {
        range: snapshot.bytes(&file, parameters.item.selection_range),
        path,
    };

    let mut files: Vec<_> = importers(snapshot, &class.path)?
        .into_par_iter()
        .map(|path| {
            let file = snapshot.project.file(&path)?;
            let mut classes = classes(&file);
            classes.retain(|class| class.superclass.is_some());

            Ok((path, file, classes))
        })
        .collect::<Result<Vec<_>>>()?;

    files.retain(|(_, _, classes)| !classes.is_empty());
    files.sort_unstable_by(|left, right| left.0.cmp(&right.0));

    snapshot.require(
        files
            .iter()
            .map(|(path, ..)| path.clone())
            .filter(|path| *path != class.path),
    )?;

    let mut found = Vec::new();

    for (path, file, classes) in &files {
        for subclass in classes {
            if let Some(superclass) = subclass.superclass
                && parent(snapshot, path, file, superclass)?.as_ref() == Some(&class)
            {
                found.push(Declaration {
                    path: path.clone(),
                    range: subclass.name.clone(),
                });
            }
        }
    }

    items(snapshot, &found).map(Some)
}

fn classes(file: &File) -> Vec<Class> {
    let tree = file.tree();

    tree.nodes()
        .filter_map(|node| match tree.node(node).kind() {
            NodeKind::Class { name, extends, .. } => Some(Class {
                name: file.node(name),
                superclass: extends.and_then(|extends| match tree.node(extends).kind() {
                    NodeKind::Extends { superclass, .. } => Some(superclass),
                    _ => None,
                }),
            }),

            _ => None,
        })
        .collect()
}

fn parent(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    superclass: NodeIndex,
) -> Result<Option<Declaration>> {
    let mut found: Vec<_> = subject::resolve(snapshot, path, file, superclass)?
        .into_iter()
        .collect();

    let name = match file.tree().node(superclass).kind() {
        NodeKind::Field { name, .. } => name,
        _ => superclass,
    };

    found.extend(
        snapshot
            .origins(path, &[file.node(name).start], Aspect::Type, None)?
            .into_iter()
            .flatten(),
    );

    for declaration in found {
        let file = snapshot.project.file(&declaration.path)?;
        let symbols = outline(&file);

        if let Some(symbol) = declared(&symbols, &declaration) {
            return Ok(Some(Declaration {
                path: declaration.path,
                range: symbol.selection.clone(),
            }));
        }
    }

    Ok(None)
}

fn declared<'symbols>(
    symbols: &'symbols [Symbol],
    declaration: &Declaration,
) -> Option<&'symbols Symbol> {
    let start = declaration.range.start..declaration.range.start;

    enclosing(symbols, &start, &[SymbolKind::Class]).filter(|symbol| {
        symbol.selection.contains(&start.start) || symbol.range == declaration.range
    })
}

fn items(snapshot: &Snapshot, found: &[Declaration]) -> Result<Vec<TypeHierarchyItem>> {
    let mut items = Vec::new();

    for declaration in found {
        let file = snapshot.project.file(&declaration.path)?;
        let symbols = outline(&file);

        let Some(symbol) = declared(&symbols, declaration) else {
            continue;
        };

        let item = TypeHierarchyItem {
            name: symbol.name.clone(),
            kind: kind(symbol.kind),
            tags: None,
            detail: None,
            uri: snapshot.uri(&declaration.path)?,
            range: snapshot.range(&file, &symbol.range),
            selection_range: snapshot.range(&file, &symbol.selection),
            data: None,
        };

        if !items.contains(&item) {
            items.push(item);
        }
    }

    Ok(items)
}
