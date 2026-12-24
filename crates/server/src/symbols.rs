use std::{ops::Range, path::Path};

use gen_lsp_types::{
    BaseSymbolInformation, DocumentSymbol, DocumentSymbolParams, DocumentSymbolResponse, Location,
    SymbolInformation, SymbolKind as Kind, WorkspaceSymbolParams,
};

use instar_project::Purpose;

use instar_syntax::{File, Symbol, SymbolKind, outline};

use rayon::iter::{IntoParallelIterator as _, ParallelIterator as _};
use serde::Deserialize as _;
use serde_json::Value;

use super::{Result, Snapshot};

const LIMIT: usize = 1000;

pub(crate) fn document(
    snapshot: &Snapshot,
    parameters: &DocumentSymbolParams,
) -> Result<Option<DocumentSymbolResponse>> {
    let path = snapshot.path(&parameters.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let symbols = outline(&file);

    let is_nested = snapshot
        .client
        .supports("/textDocument/documentSymbol/hierarchicalDocumentSymbolSupport");

    Ok(Some(if is_nested {
        DocumentSymbolResponse::DocumentSymbolList(nest(snapshot, &file, symbols))
    } else {
        let mut found = Vec::new();
        flatten(snapshot, &path, &file, &symbols, None, &mut found)?;

        DocumentSymbolResponse::SymbolInformationList(found)
    }))
}

fn nest(snapshot: &Snapshot, file: &File, symbols: Vec<Symbol>) -> Vec<DocumentSymbol> {
    symbols
        .into_iter()
        .map(|symbol| {
            let children = nest(snapshot, file, symbol.children);

            DocumentSymbol::new(
                symbol.name,
                None,
                kind(symbol.kind),
                None,
                None,
                snapshot.range(file, &symbol.range),
                snapshot.range(file, &symbol.selection),
                (!children.is_empty()).then_some(children),
            )
        })
        .collect()
}

fn flatten(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    symbols: &[Symbol],
    container: Option<&str>,
    found: &mut Vec<SymbolInformation>,
) -> Result<()> {
    for symbol in symbols {
        found.push(information(snapshot, path, file, symbol, container)?);

        flatten(
            snapshot,
            path,
            file,
            &symbol.children,
            Some(&symbol.name),
            found,
        )?;
    }

    Ok(())
}

pub(crate) fn information(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    symbol: &Symbol,
    container: Option<&str>,
) -> Result<SymbolInformation> {
    Ok(SymbolInformation::new(
        None,
        Location {
            uri: snapshot.uri(path)?,
            range: snapshot.range(file, &symbol.selection),
        },
        BaseSymbolInformation {
            name: symbol.name.clone(),
            kind: kind(symbol.kind),
            tags: None,
            container_name: container.map(ToOwned::to_owned),
        },
    ))
}

pub(crate) fn kind(kind: SymbolKind) -> Kind {
    match kind {
        SymbolKind::Function => Kind::Function,
        SymbolKind::Method => Kind::Method,
        SymbolKind::Variable => Kind::Variable,
        SymbolKind::Constant => Kind::Constant,
        SymbolKind::Type => Kind::Interface,
        SymbolKind::Class => Kind::Class,
        SymbolKind::Property => Kind::Property,
    }
}

pub(crate) fn enclosing<'symbols>(
    symbols: &'symbols [Symbol],
    range: &Range<usize>,
    kinds: &[SymbolKind],
) -> Option<&'symbols Symbol> {
    symbols
        .iter()
        .filter(|symbol| symbol.range.start <= range.start && range.end <= symbol.range.end)
        .find_map(|symbol| {
            enclosing(&symbol.children, range, kinds)
                .or_else(|| kinds.contains(&symbol.kind).then_some(symbol))
        })
}

pub(crate) fn workspace(snapshots: &[Snapshot], parameters: &Value) -> Result<Value> {
    let WorkspaceSymbolParams { query, .. } = WorkspaceSymbolParams::deserialize(parameters)?;

    if query.is_empty() {
        return Ok(Value::Array(Vec::new()));
    }

    let query = query.to_lowercase();
    let mut found = Vec::new();

    for snapshot in snapshots {
        let root = snapshot.project.root();

        let is_elsewhere = |path: &Path| {
            snapshots.iter().any(|other| {
                let nested = other.project.root();

                nested != root && nested.starts_with(root) && path.starts_with(nested)
            })
        };

        let symbols: Vec<_> = snapshot
            .project
            .select(&[], Purpose::Own)?
            .into_par_iter()
            .filter(|path| !is_elsewhere(path))
            .map(|path| {
                snapshot.proceed()?;
                let file = snapshot.project.file(&path)?;
                let mut found = Vec::new();
                flatten(snapshot, &path, &file, &outline(&file), None, &mut found)?;
                found.retain(|symbol| is_match(&symbol.base_symbol_information.name, &query));

                Ok(found)
            })
            .collect::<Result<_>>()?;

        found.extend(symbols.into_iter().flatten());
    }

    found.sort_by_cached_key(|symbol| {
        let name = symbol.base_symbol_information.name.to_lowercase();

        (
            name != query,
            !name.starts_with(&query),
            !name.contains(&query),
        )
    });

    found.truncate(LIMIT);

    Ok(serde_json::to_value(found)?)
}

fn is_match(name: &str, query: &str) -> bool {
    let mut characters = name.chars().flat_map(char::to_lowercase);

    query
        .chars()
        .all(|expected| characters.any(|character| character == expected))
}
