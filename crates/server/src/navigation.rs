use std::path::Path;

use gen_lsp_types::{
    Definition, DefinitionParams, DefinitionResponse, DocumentHighlight, DocumentHighlightKind,
    DocumentHighlightParams, Location, LocationLink, ReferenceParams, TextDocumentPositionParams,
    TypeDefinitionParams, TypeDefinitionResponse,
};

use instar_syntax::{File, Target, ancestry};
use instar_types::{Aspect, Declaration};
use vermis::tree::NodeKind;

use super::{Result, Snapshot, subject, usage};

type Search = fn(&Snapshot, &Path, &File, usize) -> Result<Vec<Declaration>>;

enum Found {
    Locations(Vec<Location>),
    Links(Vec<LocationLink>),
}

fn find(
    snapshot: &Snapshot,
    place: &TextDocumentPositionParams,
    capability: &str,
    search: Search,
) -> Result<Found> {
    let path = snapshot.path(&place.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let offset = snapshot.anchor(&file, place.position);
    let found = search(snapshot, &path, &file, offset)?;

    if snapshot.client.supports(capability) {
        links(snapshot, &path, &file, offset, &found).map(Found::Links)
    } else {
        locations(snapshot, &found).map(Found::Locations)
    }
}

pub(crate) fn definition(
    snapshot: &Snapshot,
    parameters: &DefinitionParams,
) -> Result<Option<DefinitionResponse>> {
    let found = find(
        snapshot,
        &parameters.text_document_position_params,
        "/textDocument/definition/linkSupport",
        declarations,
    )?;

    Ok(Some(match found {
        Found::Links(links) => DefinitionResponse::DefinitionLinkList(links),

        Found::Locations(locations) => {
            DefinitionResponse::Definition(Definition::LocationList(locations))
        }
    }))
}

pub(crate) fn type_definition(
    snapshot: &Snapshot,
    parameters: &TypeDefinitionParams,
) -> Result<Option<TypeDefinitionResponse>> {
    let found = find(
        snapshot,
        &parameters.text_document_position_params,
        "/textDocument/typeDefinition/linkSupport",
        types,
    )?;

    Ok(Some(match found {
        Found::Links(links) => TypeDefinitionResponse::DefinitionLinkList(links),

        Found::Locations(locations) => {
            TypeDefinitionResponse::Definition(Definition::LocationList(locations))
        }
    }))
}

pub(crate) fn declarations(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    offset: usize,
) -> Result<Vec<Declaration>> {
    let mut found = Vec::new();

    for module in snapshot.project.modules(path)? {
        for import in snapshot.project.imports(&module, &snapshot.library)? {
            if import.range.contains(&offset)
                && let Some(module) = import.module
            {
                let declaration = Declaration {
                    path: module.path,
                    range: 0..0,
                };

                if !found.contains(&declaration) {
                    found.push(declaration);
                }
            }
        }
    }

    if !found.is_empty() {
        return Ok(found);
    }

    let subject = subject::find(snapshot, path, file, offset)?;

    if let Some(subject) = &subject
        && let Some(declaration) = &subject.declaration
    {
        return Ok(vec![declaration.clone()]);
    }

    let described = snapshot.origins(path, &[offset], Aspect::Type, None)?;
    found.extend(described.into_iter().flatten());

    if found.is_empty()
        && let Some(subject) = &subject
        && let Some(first) = usage::within(snapshot, path, file, subject)?
            .into_iter()
            .find(|usage| usage.is_change)
    {
        found.push(Declaration {
            range: first.range(),
            path: first.path,
        });
    }

    Ok(found)
}

fn types(snapshot: &Snapshot, path: &Path, file: &File, offset: usize) -> Result<Vec<Declaration>> {
    let tree = file.tree();
    let nodes = ancestry(file, offset);

    if let Some(annotated) = nodes
        .iter()
        .rev()
        .take(2)
        .find(|node| matches!(tree.node(**node).kind(), NodeKind::TypeName { .. }))
    {
        return Ok(subject::resolve(snapshot, path, file, *annotated)?
            .into_iter()
            .collect());
    }

    if let Some(node) = nodes.last()
        && let Some(Target::Binding(index)) = file.names().target(*node)
        && let Some(name) = file.names().binding(index).name
        && let Some(binding) = ancestry(file, file.node(name).start).iter().rev().nth(1)
        && let NodeKind::Binding {
            annotation: Some(annotation),
            ..
        } = tree.node(*binding).kind()
        && let Some(declaration) = subject::resolve(snapshot, path, file, annotation)?
    {
        return Ok(vec![declaration]);
    }

    if let Some(subject) = subject::find(snapshot, path, file, offset)?
        && subject.target.is_none()
        && let Some(member) = subject.declaration
        && let Some(declaration) = annotated(snapshot, &member)?
    {
        return Ok(vec![declaration]);
    }

    let found = snapshot.origins(path, &[offset], Aspect::Type, None)?;

    Ok(found.into_iter().flatten().collect())
}

fn annotated(snapshot: &Snapshot, member: &Declaration) -> Result<Option<Declaration>> {
    let file = snapshot.project.file(&member.path)?;

    let annotation = ancestry(&file, member.range.start)
        .into_iter()
        .rev()
        .take(3)
        .find_map(|node| match file.tree().node(node).kind() {
            NodeKind::TypeField { annotation, .. } => Some(annotation),
            NodeKind::Binding { annotation, .. } => annotation,
            _ => None,
        });

    match annotation {
        Some(annotation) => subject::resolve(snapshot, &member.path, &file, annotation),
        None => Ok(None),
    }
}

fn locations(snapshot: &Snapshot, found: &[Declaration]) -> Result<Vec<Location>> {
    found
        .iter()
        .map(|declaration| snapshot.location(&declaration.path, &declaration.range))
        .collect()
}

fn links(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    offset: usize,
    found: &[Declaration],
) -> Result<Vec<LocationLink>> {
    let origin = subject::find(snapshot, path, file, offset)?
        .map(|subject| snapshot.range(file, &subject.range));

    Ok(locations(snapshot, found)?
        .into_iter()
        .map(|location| LocationLink {
            origin_selection_range: origin,
            target_uri: location.uri,
            target_range: location.range,
            target_selection_range: location.range,
        })
        .collect())
}

pub(crate) fn highlights(
    snapshot: &Snapshot,
    parameters: &DocumentHighlightParams,
) -> Result<Option<Vec<DocumentHighlight>>> {
    let place = &parameters.text_document_position_params;
    let path = snapshot.path(&place.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let offset = snapshot.anchor(&file, place.position);

    let Some(subject) = subject::find(snapshot, &path, &file, offset)? else {
        return Ok(None);
    };

    let usages = usage::within(snapshot, &path, &file, &subject)?;

    Ok(Some(
        usages
            .into_iter()
            .map(|usage| DocumentHighlight {
                range: snapshot.range(&file, &usage.range()),
                kind: Some(if usage.is_change {
                    DocumentHighlightKind::Write
                } else {
                    DocumentHighlightKind::Read
                }),
            })
            .collect(),
    ))
}

pub(crate) fn references(
    snapshot: &Snapshot,
    parameters: &ReferenceParams,
) -> Result<Option<Vec<Location>>> {
    let place = &parameters.text_document_position_params;
    let path = snapshot.path(&place.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let offset = snapshot.anchor(&file, place.position);

    let Some(subject) = subject::find(snapshot, &path, &file, offset)? else {
        return Ok(None);
    };

    usage::everywhere(snapshot, &path, &file, &subject)?
        .into_iter()
        .filter(|usage| parameters.context.include_declaration || !usage.is_declaration)
        .map(|usage| snapshot.location(&usage.path, &usage.range()))
        .collect::<Result<Vec<_>>>()
        .map(Some)
}
