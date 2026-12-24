use std::{
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use gen_lsp_types::{
    SemanticToken, SemanticTokens, SemanticTokensDelta, SemanticTokensDeltaParams,
    SemanticTokensDeltaResponse, SemanticTokensEdit, SemanticTokensParams,
    SemanticTokensRangeParams,
};

use serde_json::{Value, json};

use super::{Client, Result, Snapshot, highlighting::meanings};

const KINDS: [(&str, &str); 8] = [
    ("namespace", "variable"),
    ("type", "type"),
    ("typeParameter", "type"),
    ("parameter", "variable"),
    ("variable", "variable"),
    ("property", "variable"),
    ("function", "function"),
    ("method", "function"),
];

const MODIFIERS: [&str; 4] = ["declaration", "readonly", "modification", "defaultLibrary"];

#[derive(Default)]
pub(crate) struct History(Mutex<Entries>);

#[derive(Default)]
struct Entries {
    count: u64,
    files: HashMap<PathBuf, (String, Vec<SemanticToken>)>,
}

impl History {
    fn remember(
        &self,
        path: &Path,
        tokens: Vec<SemanticToken>,
    ) -> (String, Option<(String, Vec<SemanticToken>)>) {
        let mut entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        entries.count += 1;
        let name = entries.count.to_string();

        let previous = entries
            .files
            .insert(path.to_owned(), (name.clone(), tokens));

        (name, previous)
    }

    pub(crate) fn forget(&self, path: &Path) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .files
            .remove(path);
    }
}

struct Legend {
    kinds: Vec<&'static str>,
    modifiers: Vec<&'static str>,
}

impl Legend {
    fn new(client: &Client) -> Self {
        let mut kinds: Vec<_> = KINDS.iter().map(|(name, _)| *name).collect();
        kinds.retain(|name| client.accepts("/textDocument/semanticTokens/tokenTypes", name));

        let mut modifiers = MODIFIERS.to_vec();

        modifiers
            .retain(|name| client.accepts("/textDocument/semanticTokens/tokenModifiers", name));

        Self { kinds, modifiers }
    }

    fn kind(&self, name: &str) -> Option<u32> {
        let position = |name| self.kinds.iter().position(|known| *known == name);

        position(name)
            .or_else(|| {
                let (_, fallback) = KINDS.iter().find(|(known, _)| *known == name)?;

                position(fallback)
            })
            .map(|position| position as u32)
    }

    fn modifiers(&self, names: &[&str]) -> u32 {
        self.modifiers
            .iter()
            .enumerate()
            .filter(|(_, name)| names.contains(name))
            .fold(0, |bits, (position, _)| bits | 1 << position)
    }
}

pub(crate) fn capability(client: &Client) -> Value {
    let legend = Legend::new(client);

    if legend.kinds.is_empty() {
        return Value::Null;
    }

    json!({
        "legend": { "tokenTypes": legend.kinds, "tokenModifiers": legend.modifiers },
        "full": { "delta": true },
        "range": true,
    })
}

pub(crate) fn full(
    snapshot: &Snapshot,
    parameters: &SemanticTokensParams,
) -> Result<Option<SemanticTokens>> {
    let path = snapshot.path(&parameters.text_document.uri)?;
    let data = tokens(snapshot, &path, None)?;
    let (name, _) = snapshot.client.tokens.remember(&path, data.clone());

    Ok(Some(SemanticTokens {
        result_id: Some(name),
        data,
    }))
}

pub(crate) fn delta(
    snapshot: &Snapshot,
    parameters: &SemanticTokensDeltaParams,
) -> Result<Option<SemanticTokensDeltaResponse>> {
    let path = snapshot.path(&parameters.text_document.uri)?;
    let data = tokens(snapshot, &path, None)?;
    let (name, previous) = snapshot.client.tokens.remember(&path, data.clone());
    let result_id = Some(name);

    let previous = previous.filter(|(name, _)| *name == parameters.previous_result_id);

    Ok(Some(match previous {
        Some((_, previous)) => {
            SemanticTokensDeltaResponse::SemanticTokensDelta(SemanticTokensDelta {
                result_id,
                edits: difference(&previous, &data).into_iter().collect(),
            })
        }

        None => SemanticTokensDeltaResponse::SemanticTokens(SemanticTokens { result_id, data }),
    }))
}

pub(crate) fn range(
    snapshot: &Snapshot,
    parameters: &SemanticTokensRangeParams,
) -> Result<Option<SemanticTokens>> {
    let path = snapshot.path(&parameters.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let range = snapshot.bytes(&file, parameters.range);

    Ok(Some(SemanticTokens {
        result_id: None,
        data: tokens(snapshot, &path, Some(&range))?,
    }))
}

fn difference(old: &[SemanticToken], new: &[SemanticToken]) -> Option<SemanticTokensEdit> {
    let start = old
        .iter()
        .zip(new)
        .take_while(|(left, right)| left == right)
        .count();

    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(left, right)| left == right)
        .count();

    let removed = old.len() - start - end;
    let added = &new[start..new.len() - end];

    (removed > 0 || !added.is_empty()).then(|| SemanticTokensEdit {
        start: 5 * start as u32,
        delete_count: 5 * removed as u32,
        data: (!added.is_empty()).then(|| {
            added
                .iter()
                .flat_map(|token| {
                    [
                        token.delta_line,
                        token.delta_start,
                        token.length,
                        token.token_type,
                        token.token_modifiers_bitset,
                    ]
                })
                .collect()
        }),
    })
}

fn tokens(
    snapshot: &Snapshot,
    path: &Path,
    range: Option<&Range<usize>>,
) -> Result<Vec<SemanticToken>> {
    let file = snapshot.project.file(path)?;
    let legend = Legend::new(&snapshot.client);
    let mut tokens = Vec::new();
    let mut line = 0;
    let mut character = 0;

    for meaning in meanings(snapshot, path, &file)? {
        if range.is_some_and(|range| {
            meaning.range.end <= range.start || range.end <= meaning.range.start
        }) {
            continue;
        }

        let Some(kind) = legend.kind(meaning.kind) else {
            continue;
        };

        let span = snapshot.range(&file, &meaning.range);
        let start = span.start;

        tokens.push(SemanticToken {
            delta_line: start.line - line,
            delta_start: if start.line == line {
                start.character - character
            } else {
                start.character
            },
            length: span.end.character - start.character,
            token_type: kind,
            token_modifiers_bitset: legend.modifiers(&meaning.modifiers),
        });

        line = start.line;
        character = start.character;
    }

    Ok(tokens)
}
