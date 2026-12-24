use std::{collections::HashMap, ops::Range, path::Path};

use instar_syntax::{Access, File, GlobalIndex, HighlightKind, Space, Target, highlights, unwrap};
use vermis::tree::{NodeIndex, NodeKind};

use super::{Result, Snapshot};

pub(crate) struct Meaning {
    pub(crate) range: Range<usize>,
    pub(crate) kind: &'static str,
    pub(crate) modifiers: Vec<&'static str>,
}

pub(crate) fn texts(file: &File) -> impl Iterator<Item = Range<usize>> {
    highlights(file)
        .into_iter()
        .filter(|highlight| {
            matches!(
                highlight.kind,
                HighlightKind::Comment | HighlightKind::String
            )
        })
        .map(|highlight| highlight.range)
}

pub(crate) fn meanings(snapshot: &Snapshot, path: &Path, file: &File) -> Result<Vec<Meaning>> {
    let notes = notes(snapshot, path, file)?;

    Ok(highlights(file)
        .into_iter()
        .filter_map(|highlight| {
            let note = notes.get(&highlight.range.start);

            let kind = match highlight.kind {
                HighlightKind::Variable => note.and_then(|note| note.kind).unwrap_or("variable"),
                HighlightKind::Namespace => "namespace",
                HighlightKind::Type => "type",
                HighlightKind::TypeParameter => "typeParameter",
                HighlightKind::Parameter => "parameter",
                HighlightKind::Property => "property",
                HighlightKind::Function => "function",
                HighlightKind::Method => "method",
                _ => return None,
            };

            let is_change = note.is_some_and(|note| note.is_change);

            let modifiers = [
                (highlight.is_declaration, "declaration"),
                (highlight.is_constant, "readonly"),
                (is_change && !highlight.is_declaration, "modification"),
                (note.is_some_and(|note| note.is_builtin), "defaultLibrary"),
            ];

            Some(Meaning {
                range: highlight.range,
                kind,
                modifiers: modifiers
                    .into_iter()
                    .filter(|(is_present, _)| *is_present)
                    .map(|(_, name)| name)
                    .collect(),
            })
        })
        .collect())
}

#[derive(Clone, Copy, Default)]
struct Note {
    kind: Option<&'static str>,
    is_change: bool,

    is_builtin: bool,
}

fn notes(snapshot: &Snapshot, path: &Path, file: &File) -> Result<HashMap<usize, Note>> {
    let tree = file.tree();
    let names = file.names();
    let mut notes: HashMap<usize, Note> = HashMap::new();
    let start = |node: NodeIndex| file.node(node).start;

    let targets = names
        .bindings()
        .map(|(index, _)| Target::Binding(index))
        .chain(names.globals().map(|(index, _)| Target::Global(index)));

    for usage in targets.flat_map(|target| names.uses(target)) {
        if matches!(usage.access, Access::Write | Access::Update) {
            notes.entry(start(usage.node)).or_default().is_change = true;
        }
    }

    let symbols = &snapshot.library.names(&snapshot.project, path)?.symbols;
    let mut libraries: HashMap<GlobalIndex, bool> = HashMap::new();

    for (index, global) in names.globals() {
        let text = tree.text(global.name);
        let is_value = global.space == Space::Value;

        let is_builtin = if is_value {
            symbols.has_value(text)
        } else {
            symbols.has_type(text)
        };

        if !is_builtin {
            continue;
        }

        let is_library = is_value
            && snapshot
                .describe(path, start(global.name))?
                .is_some_and(|found| found.is_namespace);

        libraries.insert(index, is_library);

        let kind = is_library.then(|| {
            if symbols.has_type(text) {
                "type"
            } else {
                "namespace"
            }
        });

        for usage in names.uses(Target::Global(index)) {
            let note = notes.entry(start(usage.node)).or_default();
            note.is_builtin = true;
            note.kind = kind;
        }
    }

    for node in tree.nodes() {
        if let NodeKind::Field { receiver, name, .. } = tree.node(node).kind()
            && let Some(Target::Global(global)) = names.target(unwrap(tree, receiver))
            && libraries.get(&global) == Some(&true)
        {
            notes.entry(start(name)).or_default().is_builtin = true;
        }
    }

    Ok(notes)
}
