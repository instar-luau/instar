use std::{ops::Range, path::Path};

use gen_lsp_types::{
    ActiveParameter, Documentation, ParameterInformation, ParameterInformationLabel, SignatureHelp,
    SignatureHelpParams, SignatureInformation,
};

use instar_syntax::{File, ancestry};
use instar_types::Signature;
use vermis::tree::{NodeIndex, NodeKind};

use super::{Result, Snapshot, documentation::Article, markup::Markup};

const INFORMATION: &str = "/textDocument/signatureHelp/signatureInformation";

pub(crate) fn signatures(
    snapshot: &Snapshot,
    parameters: &SignatureHelpParams,
) -> Result<Option<SignatureHelp>> {
    let place = &parameters.text_document_position_params;
    let path = snapshot.path(&place.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let offset = snapshot.offset(&file, place.position);
    let found = find(snapshot, &path, offset)?;

    let Some(first) = found.first() else {
        return Ok(None);
    };

    let call = call(&file, offset, first.start);
    let name = call.map_or("", |call| name(&file, call));
    let position = call.map_or(0, |call| argument(&file, call, offset));

    let chosen = found
        .iter()
        .position(|signature| signature.is_chosen)
        .or_else(|| {
            found
                .iter()
                .position(|signature| signature.parameters.len() > position)
        })
        .unwrap_or_default();

    let signatures = found
        .iter()
        .map(|signature| information(snapshot, &path, signature, name, position))
        .collect::<Result<Vec<_>>>()?;

    Ok(Some(SignatureHelp {
        active_signature: Some(chosen as u32),
        active_parameter: active(&found[chosen], position),
        signatures,
    }))
}

pub(crate) fn find(snapshot: &Snapshot, path: &Path, offset: usize) -> Result<Vec<Signature>> {
    let mut found = Vec::new();

    let Some(view) = &snapshot.view else {
        return Ok(found);
    };

    for cursor in view.at(&snapshot.project, &snapshot.library, path, offset)? {
        for signature in cursor.signatures()? {
            if !found.contains(&signature) {
                found.push(signature);
            }
        }
    }

    Ok(found)
}

pub(crate) fn article(
    snapshot: &Snapshot,
    path: &Path,
    signature: &Signature,
) -> Result<Option<Article>> {
    Article::find(
        snapshot,
        path,
        &signature.documentation,
        &signature.key,
        signature.declaration.as_ref(),
    )
}

fn active(signature: &Signature, position: usize) -> Option<ActiveParameter> {
    let last = signature.parameters.len().checked_sub(1)?;

    if position <= last || signature.parameters[last].name == "..." {
        Some(ActiveParameter::Int(position.min(last) as u32))
    } else {
        None
    }
}

fn information(
    snapshot: &Snapshot,
    path: &Path,
    signature: &Signature,
    name: &str,
    position: usize,
) -> Result<SignatureInformation> {
    let client = &snapshot.client;
    let markup = Markup::negotiate(client, &format!("{INFORMATION}/documentationFormat"));

    let has_offsets = client.supports(&format!(
        "{INFORMATION}/parameterInformation/labelOffsetSupport"
    ));

    let article = article(snapshot, path, signature)?;

    let document = |text: String| {
        (!text.is_empty()).then(|| Documentation::MarkupContent(markup.content(text)))
    };

    let (label, ranges) = label(signature, name);
    let units = |offset: usize| label[..offset].encode_utf16().count() as u32;

    let parameters = signature
        .parameters
        .iter()
        .zip(&ranges)
        .enumerate()
        .map(|(position, (parameter, range))| ParameterInformation {
            label: if has_offsets {
                ParameterInformationLabel::Tuple((units(range.start), units(range.end)))
            } else {
                ParameterInformationLabel::String(label[range.clone()].to_owned())
            },
            documentation: article
                .as_ref()
                .and_then(|article| article.parameter(&parameter.name, position))
                .and_then(|text| document(markup.text(text))),
        })
        .collect();

    Ok(SignatureInformation {
        documentation: article.and_then(|article| document(article.summary(markup))),
        parameters: Some(parameters),
        active_parameter: active(signature, position)
            .filter(|_| client.supports(&format!("{INFORMATION}/activeParameterSupport"))),
        label,
    })
}

fn label(signature: &Signature, name: &str) -> (String, Vec<Range<usize>>) {
    let mut label = name.to_owned();

    if !signature.generics.is_empty() {
        label.push('<');
        label.push_str(&signature.generics.join(", "));
        label.push('>');
    }

    label.push('(');
    let mut ranges = Vec::new();

    for (index, parameter) in signature.parameters.iter().enumerate() {
        if index > 0 {
            label.push_str(", ");
        }

        let start = label.len();

        if !parameter.name.is_empty() {
            label.push_str(&parameter.name);
            label.push_str(": ");
        }

        label.push_str(&parameter.text);
        ranges.push(start..label.len());
    }

    label.push_str("): ");
    label.push_str(&signature.returns);

    (label, ranges)
}

fn call(file: &File, offset: usize, start: usize) -> Option<NodeIndex> {
    let tree = file.tree();

    ancestry(file, offset).into_iter().rev().find(|node| {
        matches!(
            tree.node(*node).kind(),
            NodeKind::Call { .. } | NodeKind::MethodCall { .. }
        ) && file.node(*node).start == start
    })
}

fn name(file: &File, call: NodeIndex) -> &str {
    let tree = file.tree();

    let node = match tree.node(call).kind() {
        NodeKind::Call { callee, .. } => match tree.node(callee).kind() {
            NodeKind::Field { receiver, name, .. }
                if !matches!(tree.node(receiver).kind(), NodeKind::Name { .. }) =>
            {
                name
            }

            NodeKind::Field { .. } | NodeKind::Name { .. } => callee,
            _ => return "",
        },

        NodeKind::MethodCall { method, .. } => method,
        _ => return "",
    };

    &file.text()[file.node(node)]
}

fn argument(file: &File, call: NodeIndex, offset: usize) -> usize {
    let tree = file.tree();

    let (NodeKind::Call { arguments, .. } | NodeKind::MethodCall { arguments, .. }) =
        tree.node(call).kind()
    else {
        return 0;
    };

    let NodeKind::Arguments { values, .. } = tree.node(arguments).kind() else {
        return 0;
    };

    tree.list(values)
        .iter()
        .filter_map(|entry| entry.separator)
        .filter(|separator| file.range(tree.token(*separator).span()).end <= offset)
        .count()
}
