use std::ops::Range;

use instar_bridge::Frontend;
use instar_core::analysis::{Symbol, SymbolKind as SourceSymbolKind};

use tower_lsp_server::{
    gen_lsp_types::{
        CallHierarchyIncomingCall, CallHierarchyIncomingCallsParams, CallHierarchyItem,
        CallHierarchyOutgoingCall, CallHierarchyOutgoingCallsParams, CallHierarchyPrepareParams,
        Range as ProtocolRange, SymbolKind, TextDocumentIdentifier, TextDocumentPositionParams,
        TypeHierarchyItem, TypeHierarchyPrepareParams, TypeHierarchySubtypesParams,
        TypeHierarchySupertypesParams,
    },
    jsonrpc::Result,
};

use super::{
    document::{self, Document, Encoding},
    error::failure,
    navigation::{kind, local, targets, usages},
    project::Project,
};

const CALLABLE: &[SourceSymbolKind] = &[SourceSymbolKind::Function, SourceSymbolKind::Method];
const CLASS: &[SourceSymbolKind] = &[SourceSymbolKind::Class];

pub(super) fn prepare_call_hierarchy(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    parameters: &CallHierarchyPrepareParams,
) -> Result<Option<Vec<CallHierarchyItem>>> {
    let items = declarations(
        project,
        frontend,
        &parameters.text_document_position_params,
        CALLABLE,
    )?;

    Ok((!items.is_empty()).then_some(items))
}

pub(super) fn incoming_calls(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    parameters: &CallHierarchyIncomingCallsParams,
) -> Result<Option<Vec<CallHierarchyIncomingCall>>> {
    let item = &parameters.item;
    let mut calls: Vec<(CallHierarchyItem, Vec<ProtocolRange>)> = Vec::new();

    let encoding = project.encoding;
    let mut has_indirect_uses = false;

    let mut record = |document: &Document, range: Range<usize>| -> Result<()> {
        let caller = match container(document.symbols(), &range, CALLABLE) {
            Some(symbol) => self::item(document, symbol, encoding)?,
            None => module(document, encoding)?,
        };

        group(&mut calls, caller, document.range(range, encoding)?);

        Ok(())
    };

    for usage in usages(project, frontend, &item.uri, item.selection_range.start)? {
        if !usage.is_declaration {
            if usage.document.outline().calls.contains(&usage.range) {
                record(&usage.document, usage.range)?;
            } else {
                has_indirect_uses = true;
            }
        }
    }

    if has_indirect_uses {
        let module = project.module(&item.uri)?;
        let document = project.snapshot(&module)?;
        let offset = document.offset(item.selection_range.start, encoding)?;
        let (line, column) = document.native_offset(offset)?;

        for site in frontend
            .callers(&project.index()?, &module, line, column)
            .map_err(failure)?
        {
            let document = project.snapshot(&site.module)?;
            record(&document, document.native_bytes(site.range)?)?;
        }
    }

    Ok(Some(
        calls
            .into_iter()
            .map(|(from, from_ranges)| CallHierarchyIncomingCall { from, from_ranges })
            .collect(),
    ))
}

pub(super) fn outgoing_calls(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    parameters: &CallHierarchyOutgoingCallsParams,
) -> Result<Option<Vec<CallHierarchyOutgoingCall>>> {
    let item = &parameters.item;
    let document = project.snapshot(&project.module(&item.uri)?)?;
    let selection = document.bytes(item.selection_range, project.encoding)?;

    let Some(function) = declared(document.symbols(), &selection, CALLABLE) else {
        return Ok(None);
    };

    let mut calls: Vec<(CallHierarchyItem, Vec<ProtocolRange>)> = Vec::new();

    for site in &document.outline().calls {
        if !is_enclosing(&function.range, site)
            || container(&function.children, site, CALLABLE).is_some()
        {
            continue;
        }

        let position = TextDocumentPositionParams {
            text_document: TextDocumentIdentifier {
                uri: item.uri.clone(),
            },
            position: document.position(site.start, project.encoding)?,
        };

        for target in declarations(project, frontend, &position, CALLABLE)? {
            group(
                &mut calls,
                target,
                document.range(site.clone(), project.encoding)?,
            );
        }
    }

    Ok(Some(
        calls
            .into_iter()
            .map(|(to, from_ranges)| CallHierarchyOutgoingCall { to, from_ranges })
            .collect(),
    ))
}

pub(super) fn prepare_type_hierarchy(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    parameters: &TypeHierarchyPrepareParams,
) -> Result<Option<Vec<TypeHierarchyItem>>> {
    let items: Vec<_> = declarations(
        project,
        frontend,
        &parameters.text_document_position_params,
        CLASS,
    )?
    .into_iter()
    .map(class)
    .collect();

    Ok((!items.is_empty()).then_some(items))
}

pub(super) fn supertypes(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    parameters: &TypeHierarchySupertypesParams,
) -> Result<Option<Vec<TypeHierarchyItem>>> {
    let item = &parameters.item;
    let document = project.snapshot(&project.module(&item.uri)?)?;
    let selection = document.bytes(item.selection_range, project.encoding)?;
    let mut items = Vec::new();

    for (name, superclass) in &document.outline().superclasses {
        if *name != selection {
            continue;
        }

        if let Some(symbol) = named(document.symbols(), &document.text[superclass.clone()]) {
            items.push(class(self::item(&document, symbol, project.encoding)?));

            continue;
        }

        let position = TextDocumentPositionParams {
            text_document: TextDocumentIdentifier {
                uri: item.uri.clone(),
            },
            position: document.position(superclass.start, project.encoding)?,
        };

        items.extend(
            declarations(project, frontend, &position, CLASS)?
                .into_iter()
                .map(class),
        );
    }

    Ok(Some(items))
}

pub(super) fn subtypes(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    parameters: &TypeHierarchySubtypesParams,
) -> Result<Option<Vec<TypeHierarchyItem>>> {
    let item = &parameters.item;
    let mut items = Vec::new();
    let module = project.module(&item.uri)?;
    let document = project.snapshot(&module)?;

    let selection = document.bytes(item.selection_range, project.encoding)?;
    let binding = local(&document, selection.start);

    for (name, superclass) in &document.outline().superclasses {
        if binding.map_or_else(
            || document.text[superclass.clone()] == item.name,
            |binding| {
                binding
                    .occurrences
                    .iter()
                    .any(|occurrence| occurrence.range == *superclass)
            },
        ) && let Some(symbol) = declared(document.symbols(), name, CLASS)
        {
            items.push(class(self::item(&document, symbol, project.encoding)?));
        }
    }

    if binding.is_some() || !project.index()?.contains(&module) {
        return Ok(Some(items));
    }

    for usage in usages(project, frontend, &item.uri, item.selection_range.start)? {
        let document = &usage.document;

        for (name, superclass) in &document.outline().superclasses {
            if *superclass == usage.range
                && let Some(symbol) = declared(document.symbols(), name, CLASS)
            {
                let subtype = class(self::item(document, symbol, project.encoding)?);

                if !items.contains(&subtype) {
                    items.push(subtype);
                }
            }
        }
    }

    Ok(Some(items))
}

fn declarations(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    position: &TextDocumentPositionParams,
    kinds: &[SourceSymbolKind],
) -> Result<Vec<CallHierarchyItem>> {
    let mut items = Vec::new();

    for should_find_types in [false, true] {
        for (document, range) in targets(project, frontend, position, should_find_types)? {
            if let Some(symbol) = declared(document.symbols(), &range, kinds) {
                let item = item(&document, symbol, project.encoding)?;

                if !items.contains(&item) {
                    items.push(item);
                }
            }
        }

        if kinds == CALLABLE && !items.is_empty() {
            break;
        }
    }

    Ok(items)
}

fn named<'source>(symbols: &'source [Symbol], name: &str) -> Option<&'source Symbol> {
    symbols.iter().find_map(|symbol| {
        if symbol.kind == SourceSymbolKind::Class && symbol.name == name {
            Some(symbol)
        } else {
            named(&symbol.children, name)
        }
    })
}

fn declared<'source>(
    symbols: &'source [Symbol],
    range: &Range<usize>,
    kinds: &[SourceSymbolKind],
) -> Option<&'source Symbol> {
    let start = range.start..range.start;

    container(symbols, &start, kinds).filter(|symbol| is_enclosing(&symbol.selection, &start))
}

fn container<'source>(
    symbols: &'source [Symbol],
    range: &Range<usize>,
    kinds: &[SourceSymbolKind],
) -> Option<&'source Symbol> {
    let symbol = symbols
        .iter()
        .find(|symbol| is_enclosing(&symbol.range, range))?;

    container(&symbol.children, range, kinds)
        .or_else(|| kinds.contains(&symbol.kind).then_some(symbol))
}

fn is_enclosing(outer: &Range<usize>, inner: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

fn group(
    calls: &mut Vec<(CallHierarchyItem, Vec<ProtocolRange>)>,
    item: CallHierarchyItem,
    range: ProtocolRange,
) {
    match calls.iter_mut().find(|(existing, _)| *existing == item) {
        Some((_, ranges)) => {
            if !ranges.contains(&range) {
                ranges.push(range);
            }
        }

        None => calls.push((item, vec![range])),
    }
}

fn item(document: &Document, symbol: &Symbol, encoding: Encoding) -> Result<CallHierarchyItem> {
    Ok(CallHierarchyItem {
        name: symbol.name.clone(),
        kind: kind(symbol.kind),
        tags: None,
        detail: None,
        uri: document.uri.clone(),
        range: document.range(symbol.range.clone(), encoding)?,
        selection_range: document.range(symbol.selection.clone(), encoding)?,
        data: None,
    })
}

fn module(document: &Document, encoding: Encoding) -> Result<CallHierarchyItem> {
    let name = document::path(&document.uri)?
        .file_name()
        .map_or_default(|name| name.to_string_lossy().into_owned());

    Ok(CallHierarchyItem {
        name,
        kind: SymbolKind::File,
        tags: None,
        detail: None,
        uri: document.uri.clone(),
        range: document.range(0..document.text.len(), encoding)?,
        selection_range: document.range(0..0, encoding)?,
        data: None,
    })
}

fn class(item: CallHierarchyItem) -> TypeHierarchyItem {
    TypeHierarchyItem {
        name: item.name,
        kind: item.kind,
        tags: item.tags,
        detail: item.detail,
        uri: item.uri,
        range: item.range,
        selection_range: item.selection_range,
        data: item.data,
    }
}
