use std::{collections::HashSet, ops::Range, path::Path};

use gen_lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemTag, CompletionItemTextEdit, CompletionList,
    CompletionParams, CompletionResponse, Documentation, InsertReplaceEdit, InsertTextFormat,
    Position, TextEdit, Uri,
};

use instar_format::Options;
use instar_syntax::{BindingKind, Edit, File, is_name, quoted};
use instar_types::{Context, Cursor, Description, Fit, Parentheses, Suggestion, SuggestionKind};
use serde::{Deserialize, Serialize};

use super::{
    Client, Result, Snapshot,
    documentation::Article,
    imports::{Import, Imports},
    literal::Literal,
    markup::Markup,
    matching::matching,
    paths, settings,
};

const ITEM: &str = "/textDocument/completion/completionItem";

#[derive(Deserialize, Serialize)]
struct Record {
    uri: Uri,
    position: Position,
    import: Option<Import>,
}

pub(crate) struct Place<'file> {
    pub(crate) snapshot: &'file Snapshot,
    pub(crate) path: &'file Path,
    pub(crate) file: &'file File,
    pub(crate) offset: usize,
    pub(crate) word: Range<usize>,
}

impl<'file> Place<'file> {
    fn new(
        snapshot: &'file Snapshot,
        path: &'file Path,
        file: &'file File,
        position: Position,
    ) -> Self {
        let offset = snapshot.offset(file, position);

        Self {
            snapshot,
            path,
            file,
            offset,
            word: word(file.text(), offset),
        }
    }

    pub(crate) fn after(
        snapshot: &'file Snapshot,
        path: &'file Path,
        file: &'file File,
        word: Range<usize>,
    ) -> Self {
        Self {
            snapshot,
            path,
            file,
            offset: word.end,
            word,
        }
    }

    pub(crate) fn prefix(&self) -> &'file str {
        &self.file.text()[self.word.start..self.offset]
    }

    pub(crate) fn edit(&self, range: &Range<usize>, new_text: String) -> CompletionItemTextEdit {
        let replace = self.snapshot.range(self.file, range);
        let has_modes = supports(&self.snapshot.client, "insertReplaceSupport");

        if has_modes && range.end > self.offset {
            CompletionItemTextEdit::InsertReplaceEdit(InsertReplaceEdit {
                new_text,
                insert: self.snapshot.range(self.file, &(range.start..self.offset)),
                replace,
            })
        } else {
            CompletionItemTextEdit::TextEdit(TextEdit {
                range: replace,
                new_text,
            })
        }
    }

    fn cursors(&self) -> Result<Vec<Cursor<'file>>> {
        let snapshot = self.snapshot;

        let Some(view) = &snapshot.view else {
            return Ok(Vec::new());
        };

        Ok(view.at(&snapshot.project, &snapshot.library, self.path, self.offset)?)
    }
}

pub(crate) fn supports(client: &Client, property: &str) -> bool {
    client.supports(&format!("{ITEM}/{property}"))
}

pub(crate) fn is_deferred(client: &Client, property: &str) -> bool {
    client.accepts(&format!("{ITEM}/resolveSupport/properties"), property)
}

pub(crate) fn complete(
    snapshot: &Snapshot,
    parameters: &CompletionParams,
) -> Result<Option<CompletionResponse>> {
    let position = &parameters.text_document_position_params;
    let uri = &position.text_document.uri;
    let path = snapshot.path(uri)?;
    let file = snapshot.project.file(&path)?;
    let place = Place::new(snapshot, &path, &file, position.position);
    let literal = Literal::at(&file, place.offset);

    if let Some(literal) = literal.as_ref().filter(|literal| literal.is_path) {
        return Ok(Some(list(false, paths::complete(&place, literal)?)));
    }

    let cursors = place.cursors()?;

    let Some((first, others)) = cursors.split_first() else {
        return Ok(None);
    };

    let mut found = first.suggest()?;

    for cursor in others {
        let mut other = cursor.suggest()?.entries;

        other.retain(|suggestion| {
            found
                .entries
                .iter()
                .all(|known| known.label != suggestion.label)
        });

        found.entries.append(&mut other);
    }

    let names: HashSet<_> = file
        .names()
        .bindings()
        .filter_map(|(_, binding)| Some(&file.text()[file.node(binding.name?)]))
        .collect();

    let is_type = found.context == Context::Type
        && !file.text()[..place.word.start].trim_end().ends_with('.');

    let is_value = matches!(found.context, Context::Expression | Context::Statement);
    let has_imports = snapshot.settings.imports != settings::Imports::Off && (is_type || is_value);

    let settings = snapshot.project.settings(&path)?;

    let suggestions = found
        .entries
        .iter()
        .filter(|suggestion| !has_imports || matching(&suggestion.label, place.prefix()).is_some());

    let mut items = Vec::with_capacity(found.entries.len());

    for suggestion in suggestions {
        let is_local = names.contains(suggestion.label.as_str());

        let mut item = item(
            &place,
            suggestion,
            found.context,
            literal.as_ref(),
            is_local,
            &settings.format,
        );

        let is_lazy = |property| is_deferred(&snapshot.client, property);

        if !is_lazy("detail") || !is_lazy("documentation") {
            describe(&place, &cursors, &mut item)?;
        }

        items.push(item);
    }

    if has_imports {
        let known: HashSet<_> = found
            .entries
            .iter()
            .filter(|suggestion| !is_type || suggestion.kind == SuggestionKind::Type)
            .map(|suggestion| suggestion.label.as_str())
            .collect();

        if let Some(imports) = Imports::new(&place, &settings.format)? {
            items.extend(imports.complete(is_type, &known)?);
        }
    }

    for item in &mut items {
        let import = item.data.take();

        item.data = Some(serde_json::to_value(Record {
            uri: uri.clone(),
            position: position.position,
            import: import.map(serde_json::from_value).transpose()?,
        })?);
    }

    items.sort_by(|left, right| left.sort_text.cmp(&right.sort_text));

    Ok(Some(list(has_imports, items)))
}

fn list(is_incomplete: bool, items: Vec<CompletionItem>) -> CompletionResponse {
    CompletionResponse::CompletionList(CompletionList {
        is_incomplete,
        items,
        ..CompletionList::default()
    })
}

pub(crate) fn resolve(snapshot: &Snapshot, item: &CompletionItem) -> Result<CompletionItem> {
    let mut item = item.clone();

    let Some(data) = item.data.clone() else {
        return Ok(item);
    };

    let record: Record = serde_json::from_value(data)?;
    let path = snapshot.path(&record.uri)?;
    let file = snapshot.project.file(&path)?;
    let place = Place::new(snapshot, &path, &file, record.position);

    match &record.import {
        None => describe(&place, &place.cursors()?, &mut item)?,

        Some(import) => {
            let settings = snapshot.project.settings(&path)?;

            if let Some(imports) = Imports::new(&place, &settings.format)? {
                imports.resolve(import, &mut item)?;
            }
        }
    }

    Ok(item)
}

fn item(
    place: &Place<'_>,
    suggestion: &Suggestion,
    context: Context,
    literal: Option<&Literal>,
    is_local: bool,
    options: &Options,
) -> CompletionItem {
    let snapshot = place.snapshot;
    let text = place.file.text();
    let label = &suggestion.label;
    let mut range = place.word.clone();
    let mut filter_text = None;
    let mut additional = Vec::new();

    let has_snippets =
        snapshot.settings.has_snippets && supports(&snapshot.client, "snippetSupport");

    let mut insertion = if suggestion.insertion.is_empty() {
        label.clone()
    } else {
        suggestion.insertion.clone()
    };

    if let Some(literal) = literal.filter(|_| context == Context::Text) {
        range = literal.range.clone();

        if suggestion.kind != SuggestionKind::Text || suggestion.fit != Fit::Value {
            insertion = literal.escape(label);
        }
    } else if suggestion.kind == SuggestionKind::Property && !is_name(label) {
        insertion = format!("[{}]", quoted(label));

        if text[..range.start].ends_with('.') {
            range.start -= 1;
            filter_text = Some(format!(".{label}"));
        }
    }

    let callback = (has_snippets && suggestion.kind == SuggestionKind::Generated)
        .then(|| callback(&insertion, options))
        .flatten();

    let is_snippet =
        has_snippets && suggestion.parentheses != Parentheses::None || callback.is_some();

    if let Some(callback) = callback {
        insertion = callback;
    } else if is_snippet {
        insertion = escape(&insertion);
    }

    match suggestion.parentheses {
        Parentheses::After if is_snippet => insertion.push_str("()$0"),
        Parentheses::Inside if is_snippet => insertion.push_str(&call(&suggestion.parameters)),
        Parentheses::After | Parentheses::Inside => insertion.push_str("()"),
        _ => {}
    }

    if suggestion.needs_colon
        && let Some(dot) = text[..place.word.start]
            .trim_end()
            .strip_suffix('.')
            .map(str::len)
    {
        additional = snapshot.edits(
            place.file,
            [Edit {
                range: dot..dot + 1,
                replacement: ":".to_owned(),
            }],
        );
    }

    let is_deprecated = suggestion.is_deprecated
        && snapshot
            .client
            .capability(&format!("{ITEM}/tagSupport"))
            .is_some();

    CompletionItem {
        label: label.clone(),
        kind: Some(kind(suggestion)),
        tags: is_deprecated.then(|| vec![CompletionItemTag::Deprecated]),
        sort_text: Some(rank(place, suggestion, is_local)),
        filter_text,
        insert_text_format: Some(if is_snippet {
            InsertTextFormat::Snippet
        } else {
            InsertTextFormat::PlainText
        }),
        text_edit: Some(place.edit(&range, insertion)),
        additional_text_edits: (!additional.is_empty()).then_some(additional),
        ..CompletionItem::default()
    }
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for character in text.chars() {
        if matches!(character, '\\' | '$' | '}') {
            escaped.push('\\');
        }

        escaped.push(character);
    }

    escaped
}

fn call(parameters: &[String]) -> String {
    if parameters.is_empty() {
        return "($0)".to_owned();
    }

    let stops: Vec<_> = parameters
        .iter()
        .enumerate()
        .map(|(index, name)| format!("${{{}:{}}}", index + 1, escape(name)))
        .collect();

    format!("({})$0", stops.join(", "))
}

fn callback(function: &str, options: &Options) -> Option<String> {
    const START: &str = "return ";

    let header = function.strip_suffix("end")?.trim_end();
    let file = File::new(format!("{START}{function}"));
    let mut parts = Vec::new();
    let mut position = 0;

    let parameters = file
        .names()
        .bindings()
        .filter(|(_, binding)| binding.kind == BindingKind::Parameter)
        .filter_map(|(_, binding)| binding.name);

    for (index, name) in parameters.enumerate() {
        let range = file.node(name);
        let (start, end) = (range.start - START.len(), range.end - START.len());

        parts.push(escape(&header[position..start]));
        parts.push(format!("${{{}:{}}}", index + 1, &header[start..end]));
        position = end;
    }

    parts.push(escape(&header[position..]));
    parts.push(format!("\n{}$0\nend", options.indent()));

    Some(parts.concat())
}

fn rank(place: &Place<'_>, suggestion: &Suggestion, is_local: bool) -> String {
    let fit = match suggestion.fit {
        Fit::Value => 0,
        Fit::Result => 1,
        _ => 2,
    };

    let origin = match suggestion.kind {
        _ if is_local => 0,
        SuggestionKind::Keyword => 1,
        _ => 2,
    };

    let quality = matching(&suggestion.label, place.prefix()).map_or(9, |quality| quality as u8);

    format!("0{fit}{quality}{origin}:{}", suggestion.label)
}

fn kind(suggestion: &Suggestion) -> CompletionItemKind {
    match suggestion.kind {
        SuggestionKind::Property if suggestion.is_method => CompletionItemKind::Method,

        SuggestionKind::Property | SuggestionKind::Binding if suggestion.is_function => {
            CompletionItemKind::Function
        }

        SuggestionKind::Property => CompletionItemKind::Property,
        SuggestionKind::Binding => CompletionItemKind::Variable,
        SuggestionKind::Keyword | SuggestionKind::Directive => CompletionItemKind::Keyword,
        SuggestionKind::Type => CompletionItemKind::Interface,
        SuggestionKind::Module => CompletionItemKind::Module,
        SuggestionKind::Generated => CompletionItemKind::Function,
        _ => CompletionItemKind::Value,
    }
}

fn describe(place: &Place<'_>, cursors: &[Cursor<'_>], item: &mut CompletionItem) -> Result<()> {
    let mut found = None;

    for cursor in cursors {
        found = cursor.detail(&item.label)?;

        if found.is_some() {
            break;
        }
    }

    let Some(found) = found else {
        return Ok(());
    };

    let markup = Markup::negotiate(
        &place.snapshot.client,
        &format!("{ITEM}/documentationFormat"),
    );

    let article = Article::find(
        place.snapshot,
        place.path,
        &found.documentation,
        &found.signature,
        found.declaration.as_ref(),
    )?;

    item.documentation = article
        .map(|article| article.render(found.is_method, markup))
        .filter(|text| !text.is_empty())
        .map(|text| Documentation::MarkupContent(markup.content(text)));

    item.detail = Some(detail(&item.label, &found)).filter(|detail| !detail.is_empty());

    Ok(())
}

fn detail(label: &str, found: &Description) -> String {
    if found.is_function {
        format!("function {label}{}", found.text)
    } else {
        found.text.clone()
    }
}

fn word(text: &str, offset: usize) -> Range<usize> {
    let is_part = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    let bytes = text.as_bytes();

    let before = bytes[..offset]
        .iter()
        .rev()
        .take_while(|byte| is_part(byte))
        .count();

    let after = bytes[offset..]
        .iter()
        .take_while(|byte| is_part(byte))
        .count();

    offset - before..offset + after
}
