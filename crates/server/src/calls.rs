use std::{ops::Range, path::Path};

use gen_lsp_types::{
    CallHierarchyIncomingCall, CallHierarchyIncomingCallsParams, CallHierarchyItem,
    CallHierarchyOutgoingCall, CallHierarchyOutgoingCallsParams, CallHierarchyPrepareParams,
    Range as Span, SymbolKind as Kind,
};

use instar_syntax::{File, Symbol, SymbolKind, outline, unwrap};
use instar_types::{Aspect, Declaration};
use rayon::iter::{IntoParallelIterator as _, ParallelIterator as _};
use vermis::tree::NodeKind;

use super::{
    Result, Snapshot,
    symbols::{enclosing, kind},
    usage::importers,
};

const CALLABLE: &[SymbolKind] = &[SymbolKind::Function, SymbolKind::Method];

pub(crate) fn prepare(
    snapshot: &Snapshot,
    parameters: &CallHierarchyPrepareParams,
) -> Result<Option<Vec<CallHierarchyItem>>> {
    let place = &parameters.text_document_position_params;
    let path = snapshot.path(&place.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let offset = snapshot.anchor(&file, place.position);
    let symbols = outline(&file);

    if let Some(symbol) = enclosing(&symbols, &(offset..offset), CALLABLE)
        && symbol.selection.contains(&offset)
    {
        return Ok(Some(vec![item(snapshot, &path, &file, symbol)?]));
    }

    let origin = snapshot
        .origins(&path, &[offset], Aspect::Type, None)?
        .pop()
        .flatten();

    let found = origin
        .map(|origin| declared(snapshot, &origin))
        .transpose()?
        .flatten();

    Ok(found.map(|item| vec![item]))
}

pub(crate) fn incoming(
    snapshot: &Snapshot,
    parameters: &CallHierarchyIncomingCallsParams,
) -> Result<Option<Vec<CallHierarchyIncomingCall>>> {
    let path = snapshot.path(&parameters.item.uri)?;
    let file = snapshot.project.file(&path)?;
    let selection = snapshot.bytes(&file, parameters.item.selection_range);
    let symbols = outline(&file);

    let Some(function) = enclosing(&symbols, &(selection.start..selection.start), CALLABLE) else {
        return Ok(None);
    };

    let mut files: Vec<_> = importers(snapshot, &path)?
        .into_par_iter()
        .map(|path| {
            let file = snapshot.project.file(&path)?;
            let sites = sites(&file);

            Ok((path, file, sites))
        })
        .collect::<Result<Vec<_>>>()?;

    files.retain(|(_, _, sites)| !sites.is_empty());
    files.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    snapshot.require(files.iter().map(|(path, ..)| path.clone()))?;
    let mut calls = Vec::new();

    for (caller, file, sites) in &files {
        snapshot.proceed()?;
        let offsets: Vec<_> = sites.iter().map(|site| site.start).collect();
        let origins = snapshot.origins(caller, &offsets, Aspect::Type, None)?;
        let mut symbols = None;

        for (site, origin) in sites.iter().zip(origins) {
            if !origin.is_some_and(|origin| origin.path == path && is_origin(function, &origin)) {
                continue;
            }

            let symbols = symbols.get_or_insert_with(|| outline(file));

            let from = match enclosing(symbols, site, CALLABLE) {
                Some(symbol) => item(snapshot, caller, file, symbol)?,
                None => whole(snapshot, caller, file)?,
            };

            group(&mut calls, from, snapshot.range(file, site));
        }
    }

    Ok(Some(
        calls
            .into_iter()
            .map(|(from, from_ranges)| CallHierarchyIncomingCall { from, from_ranges })
            .collect(),
    ))
}

pub(crate) fn outgoing(
    snapshot: &Snapshot,
    parameters: &CallHierarchyOutgoingCallsParams,
) -> Result<Option<Vec<CallHierarchyOutgoingCall>>> {
    let path = snapshot.path(&parameters.item.uri)?;
    let file = snapshot.project.file(&path)?;
    let selection = snapshot.bytes(&file, parameters.item.selection_range);
    let symbols = outline(&file);

    let Some(function) = enclosing(&symbols, &(selection.start..selection.start), CALLABLE) else {
        return Ok(None);
    };

    let sites: Vec<_> = sites(&file)
        .into_iter()
        .filter(|site| {
            enclosing(&symbols, site, CALLABLE)
                .is_some_and(|symbol| symbol.selection == function.selection)
        })
        .collect();

    let offsets: Vec<_> = sites.iter().map(|site| site.start).collect();
    let mut calls = Vec::new();

    for (site, origin) in sites
        .iter()
        .zip(snapshot.origins(&path, &offsets, Aspect::Type, None)?)
    {
        if let Some(origin) = origin
            && let Some(to) = declared(snapshot, &origin)?
        {
            group(&mut calls, to, snapshot.range(&file, site));
        }
    }

    Ok(Some(
        calls
            .into_iter()
            .map(|(to, from_ranges)| CallHierarchyOutgoingCall { to, from_ranges })
            .collect(),
    ))
}

fn sites(file: &File) -> Vec<Range<usize>> {
    let tree = file.tree();

    tree.nodes()
        .filter_map(|node| match tree.node(node).kind() {
            NodeKind::Call { callee, .. } => {
                let callee = unwrap(tree, callee);

                match tree.node(callee).kind() {
                    NodeKind::Name { .. } => Some(callee),
                    NodeKind::Field { name, .. } => Some(name),
                    _ => None,
                }
            }

            NodeKind::MethodCall { method, .. } => Some(method),
            _ => None,
        })
        .map(|name| file.node(name))
        .filter(|range| !range.is_empty())
        .collect()
}

fn is_origin(symbol: &Symbol, origin: &Declaration) -> bool {
    symbol.selection.contains(&origin.range.start)
        || (symbol.range.start <= origin.range.start && symbol.range.end == origin.range.end)
}

fn declared(snapshot: &Snapshot, origin: &Declaration) -> Result<Option<CallHierarchyItem>> {
    let file = snapshot.project.file(&origin.path)?;
    let start = origin.range.start..origin.range.start;

    enclosing(&outline(&file), &start, CALLABLE)
        .filter(|symbol| is_origin(symbol, origin))
        .map(|symbol| item(snapshot, &origin.path, &file, symbol))
        .transpose()
}

fn group(calls: &mut Vec<(CallHierarchyItem, Vec<Span>)>, item: CallHierarchyItem, range: Span) {
    match calls.iter_mut().find(|(known, _)| *known == item) {
        Some((_, ranges)) => ranges.push(range),
        None => calls.push((item, vec![range])),
    }
}

fn item(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    symbol: &Symbol,
) -> Result<CallHierarchyItem> {
    Ok(CallHierarchyItem {
        name: symbol.name.clone(),
        kind: kind(symbol.kind),
        tags: None,
        detail: None,
        uri: snapshot.uri(path)?,
        range: snapshot.range(file, &symbol.range),
        selection_range: snapshot.range(file, &symbol.selection),
        data: None,
    })
}

fn whole(snapshot: &Snapshot, path: &Path, file: &File) -> Result<CallHierarchyItem> {
    Ok(CallHierarchyItem {
        name: path
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned()),
        kind: Kind::File,
        tags: None,
        detail: None,
        uri: snapshot.uri(path)?,
        range: snapshot.range(file, &(0..file.text().len())),
        selection_range: snapshot.range(file, &(0..0)),
        data: None,
    })
}
