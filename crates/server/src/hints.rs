use std::path::Path;

use gen_lsp_types::{InlayHint, InlayHintKind, InlayHintParams, Label, Tooltip, Uri};
use instar_syntax::{File, Target, ancestry, unwrap};
use instar_types::{Hint, HintKind};
use serde::{Deserialize, Serialize};
use vermis::tree::{NodeIndex, NodeKind};

use super::{
    Result, Snapshot, hover, markup::Markup, settings::Hint as Setting, shortening::brief,
    signatures,
};

const LIMIT: usize = 40;

#[derive(Deserialize, Serialize)]
struct Record {
    uri: Uri,
    offset: usize,
    kind: Setting,
    text: String,
}

pub(crate) fn hints(
    snapshot: &Snapshot,
    parameters: &InlayHintParams,
) -> Result<Option<Vec<InlayHint>>> {
    let uri = &parameters.text_document.uri;
    let path = snapshot.path(uri)?;
    let file = snapshot.project.file(&path)?;
    let range = snapshot.bytes(&file, parameters.range);

    let Some(view) = &snapshot.view else {
        return Ok(None);
    };

    let is_lazy = snapshot.client.accepts(
        "/textDocument/inlayHint/resolveSupport/properties",
        "tooltip",
    );

    let mut hints = Vec::new();

    for hint in view.hints(&snapshot.project, &path)? {
        if !(range.start..=range.end).contains(&hint.offset) || !is_wanted(snapshot, &file, &hint) {
            continue;
        }

        let is_parameter = hint.kind == HintKind::Parameter;

        let record = Record {
            uri: uri.clone(),
            offset: hint.offset,
            kind: setting(hint.kind),
            text: if is_parameter {
                hint.name.clone()
            } else {
                hint.text.clone()
            },
        };

        hints.push(InlayHint {
            position: snapshot.range(&file, &(hint.offset..hint.offset)).start,
            label: Label::String(if is_parameter {
                format!("{}:", hint.name)
            } else {
                format!(": {}", brief(&hint.text, LIMIT))
            }),
            kind: Some(if is_parameter {
                InlayHintKind::Parameter
            } else {
                InlayHintKind::Type
            }),
            text_edits: None,
            tooltip: if is_lazy {
                None
            } else {
                explain(snapshot, &path, &record)?
            },
            padding_left: Some(false),
            padding_right: Some(is_parameter),
            data: if is_lazy {
                Some(serde_json::to_value(record)?)
            } else {
                None
            },
        });
    }

    Ok(Some(hints))
}

pub(crate) fn resolve(snapshot: &Snapshot, hint: &InlayHint) -> Result<InlayHint> {
    let mut hint = hint.clone();

    if let Some(data) = &hint.data {
        let record: Record = serde_json::from_value(data.clone())?;
        let path = snapshot.path(&record.uri)?;
        hint.tooltip = explain(snapshot, &path, &record)?;
    }

    Ok(hint)
}

fn setting(kind: HintKind) -> Setting {
    match kind {
        HintKind::Return => Setting::Returns,
        HintKind::Parameter => Setting::Parameters,
        _ => Setting::Types,
    }
}

fn is_wanted(snapshot: &Snapshot, file: &File, hint: &Hint) -> bool {
    snapshot.settings.hints.has(setting(hint.kind))
        && !is_import(file, hint)
        && !is_obvious(file, hint)
}

fn value(file: &File, hint: &Hint) -> Option<NodeIndex> {
    let names = file.names();

    let name = ancestry(file, hint.offset.checked_sub(1)?)
        .into_iter()
        .rev()
        .find(|node| matches!(file.tree().node(*node).kind(), NodeKind::Name { .. }))?;

    match names.target(name)? {
        Target::Binding(binding) if hint.kind == HintKind::Type => names.binding(binding).value,
        _ => None,
    }
}

fn is_import(file: &File, hint: &Hint) -> bool {
    let tree = file.tree();

    value(file, hint).is_some_and(|value| {
        matches!(
            tree.node(unwrap(tree, value)).kind(),
            NodeKind::Call { callee, .. } if tree.text(callee) == b"require"
        )
    })
}

fn is_obvious(file: &File, hint: &Hint) -> bool {
    let tree = file.tree();

    if hint.kind == HintKind::Parameter {
        return ancestry(file, hint.offset).into_iter().any(|node| {
            if file.node(node).start != hint.offset {
                return false;
            }

            let name = match tree.node(node).kind() {
                NodeKind::Name { .. } => node,
                NodeKind::Field { name, .. } => name,
                _ => return false,
            };

            tree.text(name) == hint.name.as_bytes() && is_argument(file, node)
        });
    }

    value(file, hint).is_some_and(|value| {
        matches!(
            tree.node(value).kind(),
            NodeKind::Nil { .. }
                | NodeKind::Boolean { .. }
                | NodeKind::Number { .. }
                | NodeKind::String { .. }
        )
    })
}

fn is_argument(file: &File, node: NodeIndex) -> bool {
    let tree = file.tree();

    ancestry(file, file.node(node).start)
        .into_iter()
        .any(|parent| match tree.node(parent).kind() {
            NodeKind::Arguments { values, .. } => {
                tree.list(values).iter().any(|entry| entry.node == node)
            }

            _ => false,
        })
}

fn explain(snapshot: &Snapshot, path: &Path, record: &Record) -> Result<Option<Tooltip>> {
    let markup = Markup::negotiate(&snapshot.client, "/textDocument/hover/contentFormat");

    let text = match record.kind {
        Setting::Parameters => {
            let signatures = signatures::find(snapshot, path, record.offset)?;

            let Some(signature) = signatures.first() else {
                return Ok(None);
            };

            let position = signature
                .parameters
                .iter()
                .position(|parameter| parameter.name == record.text);

            let Some(position) = position else {
                return Ok(None);
            };

            let parameter = &signature.parameters[position];
            let article = signatures::article(snapshot, path, signature)?;

            let description = article
                .as_ref()
                .and_then(|article| article.parameter(&parameter.name, position))
                .map_or_default(|text| markup.text(text));

            markup.join(&[
                markup.code(&format!("{}: {}", parameter.name, parameter.text)),
                description,
            ])
        }

        Setting::Types => {
            let found = match record.offset.checked_sub(1) {
                Some(offset) => hover::text(snapshot, path, offset, markup)?,
                None => None,
            };

            let Some((_, text)) = found else {
                return Ok(None);
            };

            text
        }

        Setting::Returns => markup.code(&record.text),
    };

    Ok(Some(Tooltip::MarkupContent(markup.content(text))))
}
