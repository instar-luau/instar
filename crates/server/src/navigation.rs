use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    ops::{ControlFlow, Range},
    path::Path,
    sync::Arc,
    thread,
};

use instar_bridge::{Frontend, OccurrenceRole, SourceLocation};
use instar_core::analysis::{Binding, Symbol, SymbolKind as SourceSymbolKind};
use tokio::{sync::Mutex, task};

use tower_lsp_server::{
    gen_lsp_types::{
        BaseSymbolInformation, Definition, DefinitionLink, DefinitionParams, DefinitionResponse,
        DocumentHighlight, DocumentHighlightKind, DocumentHighlightParams, DocumentLink,
        DocumentLinkParams, DocumentSymbol, DocumentSymbolParams, DocumentSymbolResponse, Location,
        Position, ReferenceParams, SymbolInformation, SymbolKind, TextDocumentPositionParams,
        TypeDefinitionParams, TypeDefinitionResponse, Uri,
    },
    jsonrpc::{Error, Result},
};

use super::{
    connection::{Connection, Operation},
    document::{self, Document, Encoding},
    error::failure,
    project::Project,
};

const LIMIT: usize = 1000;
const PARALLEL_BYTES: usize = 32 * 1024;

pub(super) fn goto_definition(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    parameters: &DefinitionParams,
) -> Result<Option<DefinitionResponse>> {
    let supports_links = project.has_capability("/textDocument/definition/linkSupport");

    let links = definitions(
        project,
        frontend,
        &parameters.text_document_position_params,
        false,
        supports_links,
    )?;

    Ok(Some(if supports_links {
        DefinitionResponse::DefinitionLinkList(links)
    } else {
        DefinitionResponse::Definition(Definition::LocationList(locations(links)))
    }))
}

pub(super) fn goto_type_definition(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    parameters: &TypeDefinitionParams,
) -> Result<Option<TypeDefinitionResponse>> {
    let supports_links = project.has_capability("/textDocument/typeDefinition/linkSupport");

    let links = definitions(
        project,
        frontend,
        &parameters.text_document_position_params,
        true,
        supports_links,
    )?;

    Ok(Some(if supports_links {
        TypeDefinitionResponse::DefinitionLinkList(links)
    } else {
        TypeDefinitionResponse::Definition(Definition::LocationList(locations(links)))
    }))
}

pub(super) fn references_source(
    project: &mut Project,
    parameters: &ReferenceParams,
) -> Result<ControlFlow<Option<Vec<Location>>>> {
    let position = &parameters.text_document_position_params;
    let module = project.module(&position.text_document.uri)?;
    let document = project.snapshot(&module)?;
    let offset = document.anchor(position.position, project.encoding)?;

    let Some(binding) = local(&document, offset) else {
        return Ok(ControlFlow::Continue(()));
    };

    binding
        .occurrences
        .iter()
        .filter(|occurrence| {
            parameters.context.include_declaration || occurrence.range != binding.declaration
        })
        .map(|occurrence| {
            Ok(Location {
                uri: document.uri.clone(),
                range: document.range(occurrence.range.clone(), project.encoding)?,
            })
        })
        .collect::<Result<Vec<_>>>()
        .map(|locations| ControlFlow::Break(Some(locations)))
}

pub(super) fn local(document: &Document, offset: usize) -> Option<&Binding> {
    let (binding, _) = document.analysis().binding(offset)?;

    (!binding.is_exported).then_some(binding)
}

pub(super) fn references(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    parameters: ReferenceParams,
) -> Result<Option<Vec<Location>>> {
    let position = parameters.text_document_position_params;
    let mut result = Vec::new();

    for usage in usages(
        project,
        frontend,
        &position.text_document.uri,
        position.position,
    )? {
        if parameters.context.include_declaration || !usage.is_declaration {
            let location = Location {
                uri: usage.document.uri.clone(),
                range: usage.document.range(usage.range, project.encoding)?,
            };

            if !result.contains(&location) {
                result.push(location);
            }
        }
    }

    Ok(Some(result))
}

pub(super) struct Usage {
    pub(super) document: Document,
    pub(super) range: Range<usize>,
    pub(super) is_declaration: bool,
}

pub(super) fn usages(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    uri: &Uri,
    position: Position,
) -> Result<Vec<Usage>> {
    let module = project.module(uri)?;
    let document = project.snapshot(&module)?;
    let offset = document.anchor(position, project.encoding)?;

    if let Some(binding) = local(&document, offset) {
        return Ok(lexical(&document, binding));
    }

    let (line, column) = document.native_offset(offset)?;

    let declarations = frontend
        .occurrences(&module, line, column, false)
        .map_err(failure)?;

    let mut result = Vec::new();

    if declarations.is_empty() {
        if let Some(binding) = document.analysis().bindings.iter().find(|binding| {
            binding
                .occurrences
                .iter()
                .any(|occurrence| is_contained(&occurrence.range, offset))
        }) {
            return Ok(lexical(&document, binding));
        }

        return Ok(result);
    }

    for declaration in &declarations {
        result.push(usage(project, &declaration.declaration, true)?);
    }

    let mut modules = project.index()?;

    if modules.binary_search(&module).is_err() {
        Arc::make_mut(&mut modules).push(module);
    }

    for occurrence in frontend
        .references(&modules, &declarations)
        .map_err(failure)?
    {
        result.push(usage(
            project,
            &occurrence.location,
            occurrence.role == OccurrenceRole::Declaration,
        )?);
    }

    Ok(result)
}

fn lexical(document: &Document, binding: &Binding) -> Vec<Usage> {
    binding
        .occurrences
        .iter()
        .map(|occurrence| Usage {
            document: document.clone(),
            range: occurrence.range.clone(),
            is_declaration: occurrence.range == binding.declaration,
        })
        .collect()
}

fn usage(project: &mut Project, source: &SourceLocation, is_declaration: bool) -> Result<Usage> {
    let document = project.snapshot(&source.module)?;
    let range = document.native_bytes(source.range)?;

    Ok(Usage {
        document,
        range,
        is_declaration,
    })
}

pub(super) fn document_highlight_source(
    project: &mut Project,
    parameters: &DocumentHighlightParams,
) -> Result<ControlFlow<Option<Vec<DocumentHighlight>>>> {
    let position = &parameters.text_document_position_params;
    let module = project.module(&position.text_document.uri)?;
    let document = project.snapshot(&module)?;
    let offset = document.offset(position.position, project.encoding)?;

    if let Some(binding) = document.analysis().bindings.iter().find(|binding| {
        binding
            .occurrences
            .iter()
            .any(|occurrence| is_contained(&occurrence.range, offset))
    }) {
        return binding
            .occurrences
            .iter()
            .map(|occurrence| {
                Ok(DocumentHighlight {
                    range: document.range(occurrence.range.clone(), project.encoding)?,
                    kind: Some(if occurrence.access.is_write() {
                        DocumentHighlightKind::Write
                    } else {
                        DocumentHighlightKind::Read
                    }),
                })
            })
            .collect::<Result<Vec<_>>>()
            .map(|highlights| ControlFlow::Break(Some(highlights)));
    }

    Ok(ControlFlow::Continue(()))
}

pub(super) fn document_highlight(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    parameters: DocumentHighlightParams,
) -> Result<Option<Vec<DocumentHighlight>>> {
    let position = parameters.text_document_position_params;
    let module = project.module(&position.text_document.uri)?;
    let document = project.snapshot(&module)?;

    let (line, column) = document.native(position.position, project.encoding)?;

    let occurrences = frontend
        .occurrences(&module, line, column, true)
        .map_err(failure)?;

    let mut result = Vec::new();

    for occurrence in occurrences {
        let highlight = DocumentHighlight {
            range: document.native_range(occurrence.location.range, project.encoding)?,
            kind: Some(match occurrence.role {
                OccurrenceRole::Declaration | OccurrenceRole::Write | OccurrenceRole::ReadWrite => {
                    DocumentHighlightKind::Write
                }

                OccurrenceRole::Read | OccurrenceRole::Type => DocumentHighlightKind::Read,
                _ => DocumentHighlightKind::Text,
            }),
        };

        if !result.contains(&highlight) {
            result.push(highlight);
        }
    }

    Ok(Some(result))
}

pub(super) fn document_symbol(
    project: &mut Project,
    parameters: &DocumentSymbolParams,
) -> Result<Option<DocumentSymbolResponse>> {
    let module = project.module(&parameters.text_document.uri)?;
    let document = project.snapshot(&module)?;

    Ok(Some(
        if project.has_capability("/textDocument/documentSymbol/hierarchicalDocumentSymbolSupport")
        {
            DocumentSymbolResponse::DocumentSymbolList(
                document
                    .symbols()
                    .iter()
                    .map(|symbol| outline(&document, symbol, project.encoding))
                    .collect::<Result<_>>()?,
            )
        } else {
            let mut result = Vec::new();

            flatten(
                &document,
                document.symbols(),
                None,
                project.encoding,
                &mut result,
            )?;

            DocumentSymbolResponse::SymbolInformationList(result)
        },
    ))
}

pub(super) async fn symbol(
    connection: &Connection,
    operation: &Arc<Operation>,
    root: &Uri,
    query: String,
) -> Result<Vec<SymbolInformation>> {
    static PREPARATION: Mutex<()> = Mutex::const_new(());

    let mut search = Search {
        query,
        information: Vec::new(),
        offset: 0,
        generation: None,
    };

    loop {
        let result = connection
            .source(root.clone(), Arc::clone(operation), move |project| {
                let pending = search.collect(project)?;

                Ok((search, pending))
            })
            .await?;

        let (next, pending) = result;

        if pending.is_empty() {
            return Ok(next.information);
        }

        let guard = PREPARATION.lock().await;
        let operation = Arc::clone(operation);

        task::spawn_blocking(move || {
            prepare(pending, &operation);
            drop(guard);
        })
        .await
        .map_err(failure)?;

        search = next;
    }
}

struct Search {
    query: String,
    information: Vec<SymbolInformation>,
    offset: usize,
    generation: Option<u64>,
}

impl Search {
    fn collect(&mut self, project: &mut Project) -> Result<Vec<Document>> {
        if self.query.is_empty() {
            return Ok(Vec::new());
        }

        if *self.generation.get_or_insert(project.generation) != project.generation {
            return Err(Error::content_modified());
        }

        let modules = project.index()?;

        for chunk in modules.get(self.offset..).unwrap_or_default().chunks(LIMIT) {
            let mut errors = project
                .workspace
                .prefetch(chunk.iter().map(String::as_str).filter(|module| {
                    project.documents.get(module).is_none()
                        && !project.observed.contains_key(*module)
                }));

            let documents: Vec<_> = chunk
                .iter()
                .map(|module| match errors.remove(module.as_str()) {
                    Some(error) => Err(failure(error)),
                    None => project.snapshot(module),
                })
                .collect();

            let pending: Vec<_> = documents
                .iter()
                .flatten()
                .filter(|document| !document.has_outline())
                .cloned()
                .collect();

            if pending.len() > 1
                && pending
                    .iter()
                    .map(|document| document.text.len())
                    .sum::<usize>()
                    >= PARALLEL_BYTES
            {
                return Ok(pending);
            }

            for document in documents {
                let document = document?;

                indexed(
                    &document,
                    document.symbols(),
                    None,
                    &self.query,
                    project.encoding,
                    &mut self.information,
                )?;

                if self.information.len() == LIMIT {
                    return Ok(Vec::new());
                }
            }

            self.offset += chunk.len();
        }

        Ok(Vec::new())
    }
}

fn prepare(mut pending: Vec<Document>, operation: &Operation) {
    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(pending.len());

    pending.sort_unstable_by_key(|document| Reverse(document.text.len()));

    thread::scope(|scope| {
        let load = |offset| {
            for document in pending.iter().skip(offset).step_by(workers) {
                if operation.is_cancelled() {
                    break;
                }

                document.outline();
            }
        };

        for offset in 1..workers {
            scope.spawn(move || load(offset));
        }

        load(0);
    });
}

pub(super) fn document_link(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    parameters: &DocumentLinkParams,
) -> Result<Option<Vec<DocumentLink>>> {
    let module = project.module(&parameters.text_document.uri)?;
    let document = project.snapshot(&module)?;
    let mut links = Vec::new();

    let mut imports = BTreeMap::new();

    for import in frontend.imports(&module).map_err(failure)? {
        if import.location.module != module {
            continue;
        }

        let range = document.native_bytes(import.location.range)?;

        imports
            .entry((range.start, range.end))
            .or_insert_with(BTreeSet::new)
            .insert(import.target);
    }

    for ((start, end), targets) in imports {
        let mut targets = targets.into_iter();

        if let Some(target) = targets.next()
            && targets.next().is_none()
            && Path::new(&target).is_absolute()
        {
            links.push(DocumentLink {
                range: document.range(start..end, project.encoding)?,
                target: Some(document::uri(Path::new(&target))?),
                tooltip: None,
                data: None,
            });
        }
    }

    for link in &document.analysis().links {
        links.push(DocumentLink {
            range: document.range(link.range.clone(), project.encoding)?,
            target: Some(link.target.parse().map_err(failure)?),
            tooltip: None,
            data: None,
        });
    }

    Ok(Some(links))
}

pub(super) fn targets(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    position: &TextDocumentPositionParams,
    should_find_types: bool,
) -> Result<Vec<(Document, Range<usize>)>> {
    let module = project.module(&position.text_document.uri)?;
    let document = project.snapshot(&module)?;
    let offset = document.anchor(position.position, project.encoding)?;
    let (line, column) = document.native_offset(offset)?;
    let mut result = Vec::new();

    for declaration in frontend
        .definitions(&module, line, column, should_find_types)
        .map_err(failure)?
    {
        if let Some(target) = project.document(&declaration.module)? {
            let range = target.native_bytes(declaration.range)?;
            result.push((target, range));
        }
    }

    if result.is_empty()
        && !should_find_types
        && let Some(binding) = document.analysis().bindings.iter().find(|binding| {
            binding
                .occurrences
                .iter()
                .any(|occurrence| is_contained(&occurrence.range, offset))
        })
    {
        result.push((document.clone(), binding.declaration.clone()));
    }

    Ok(result)
}

fn definitions(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    position: &TextDocumentPositionParams,
    should_find_types: bool,
    supports_links: bool,
) -> Result<Vec<DefinitionLink>> {
    let origin = if supports_links {
        let module = project.module(&position.text_document.uri)?;
        let document = project.snapshot(&module)?;
        let offset = document.anchor(position.position, project.encoding)?;

        document
            .analysis()
            .tokens
            .iter()
            .find(|token| token.range.contains(&offset))
            .map(|token| document.range(token.range.clone(), project.encoding))
            .transpose()?
    } else {
        None
    };

    let mut result = Vec::new();

    for (target, bytes) in targets(project, frontend, position, should_find_types)? {
        let selection = target.range(bytes.clone(), project.encoding)?;

        let range = supports_links
            .then(|| enclosing(target.symbols(), &bytes))
            .flatten()
            .map(|symbol| target.range(symbol.range.clone(), project.encoding))
            .transpose()?
            .unwrap_or(selection);

        let definition = DefinitionLink {
            origin_selection_range: origin,
            target_uri: target.uri,
            target_range: range,
            target_selection_range: selection,
        };

        if !result.contains(&definition) {
            result.push(definition);
        }
    }

    Ok(result)
}

fn locations(links: Vec<DefinitionLink>) -> Vec<Location> {
    links
        .into_iter()
        .map(|link| Location {
            uri: link.target_uri,
            range: link.target_selection_range,
        })
        .collect()
}

fn is_contained(range: &Range<usize>, offset: usize) -> bool {
    range.start <= offset && offset <= range.end
}

fn enclosing<'source>(symbols: &'source [Symbol], range: &Range<usize>) -> Option<&'source Symbol> {
    symbols.iter().find_map(|symbol| {
        if symbol.range.start <= range.start && range.end <= symbol.range.end {
            enclosing(&symbol.children, range).or(Some(symbol))
        } else {
            None
        }
    })
}

fn outline(document: &Document, symbol: &Symbol, encoding: Encoding) -> Result<DocumentSymbol> {
    let children = symbol
        .children
        .iter()
        .map(|child| outline(document, child, encoding))
        .collect::<Result<Vec<_>>>()?;

    Ok(DocumentSymbol::new(
        symbol.name.clone(),
        None,
        kind(symbol.kind),
        None,
        None,
        document.range(symbol.range.clone(), encoding)?,
        document.range(symbol.selection.clone(), encoding)?,
        (!children.is_empty()).then_some(children),
    ))
}

fn information(
    document: &Document,
    symbol: &Symbol,
    container: Option<&str>,
    encoding: Encoding,
) -> Result<SymbolInformation> {
    Ok(SymbolInformation::new(
        None,
        Location {
            uri: document.uri.clone(),
            range: document.range(symbol.range.clone(), encoding)?,
        },
        BaseSymbolInformation {
            name: symbol.name.clone(),
            kind: kind(symbol.kind),
            tags: None,
            container_name: container.map(str::to_owned),
        },
    ))
}

fn flatten(
    document: &Document,
    symbols: &[Symbol],
    container: Option<&str>,
    encoding: Encoding,
    result: &mut Vec<SymbolInformation>,
) -> Result<()> {
    for symbol in symbols {
        result.push(information(document, symbol, container, encoding)?);

        flatten(
            document,
            &symbol.children,
            Some(&symbol.name),
            encoding,
            result,
        )?;
    }

    Ok(())
}

fn indexed(
    document: &Document,
    symbols: &[Symbol],
    container: Option<&str>,
    query: &str,
    encoding: Encoding,
    result: &mut Vec<SymbolInformation>,
) -> Result<()> {
    for symbol in symbols {
        indexed(
            document,
            &symbol.children,
            Some(&symbol.name),
            query,
            encoding,
            result,
        )?;

        if result.len() == LIMIT {
            break;
        }

        if is_match(&symbol.name, query) {
            result.push(information(document, symbol, container, encoding)?);

            if result.len() == LIMIT {
                break;
            }
        }
    }

    Ok(())
}

pub(super) fn kind(kind: SourceSymbolKind) -> SymbolKind {
    match kind {
        SourceSymbolKind::Function => SymbolKind::Function,
        SourceSymbolKind::Method => SymbolKind::Method,
        SourceSymbolKind::Variable => SymbolKind::Variable,
        SourceSymbolKind::Constant => SymbolKind::Constant,
        SourceSymbolKind::Type => SymbolKind::Interface,
        SourceSymbolKind::Class => SymbolKind::Class,
        SourceSymbolKind::Property => SymbolKind::Property,
    }
}

fn is_match(name: &str, query: &str) -> bool {
    if name.is_ascii() {
        let mut bytes = name.bytes();

        return query.bytes().all(|expected| {
            bytes
                .by_ref()
                .any(|byte| byte.to_ascii_lowercase() == expected)
        });
    }

    let name = name.to_lowercase();
    let mut characters = name.chars();

    query
        .chars()
        .all(|expected| characters.by_ref().any(|character| character == expected))
}
