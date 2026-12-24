use std::{
    collections::{BTreeMap, HashMap, btree_map::Entry},
    ops::Range,
};

use instar_syntax::is_name;
use instar_types::Builtin;
use pulldown_cmark::{CodeBlockKind, Event, OffsetIter, Parser, Tag, TagEnd};

use super::{
    Error,
    documents::{Document, Documents},
    markdown::{OPTIONS, html},
};

pub(crate) const SOURCES: &[(&str, &str)] = &[
    (
        "https://luau.org/library/",
        "https://raw.githubusercontent.com/luau-lang/site/master/src/content/docs/reference/library.md",
    ),
    (
        "https://luau.org/types-library/",
        "https://raw.githubusercontent.com/luau-lang/site/master/src/content/docs/reference/types-library.md",
    ),
    (
        "https://rfcs.luau.org/function-coroutine-finally.html",
        "https://raw.githubusercontent.com/luau-lang/rfcs/master/docs/function-coroutine-finally.md",
    ),
];

pub(crate) const ADDITIONS: &[(&str, &str)] = &[
    ("@luau/globaltype/vector.x", "@luau/globaltype/vector"),
    ("@luau/globaltype/vector.y", "@luau/globaltype/vector"),
    ("@luau/globaltype/vector.z", "@luau/globaltype/vector"),
];

const IMPORTS: &[(&str, &str)] = &[
    (
        "@luau/globaltype/vector",
        "https://luau.org/library/#vector-library",
    ),
    ("@luau/global/types", "https://luau.org/types-library/"),
    (
        "@luau/globaltype/type",
        "https://luau.org/types-library/#type-instance",
    ),
    (
        "@luau/global/coroutine.finally",
        "https://rfcs.luau.org/function-coroutine-finally.html#design",
    ),
];

const TYPES: &[&str] = &[
    "singletontype",
    "generictype",
    "tabletype",
    "functiontype",
    "uniontype",
    "intersectiontype",
    "externtype",
];

struct Section {
    range: Range<usize>,
    names: Vec<String>,
    link: String,
}

pub(crate) fn read(
    guides: &BTreeMap<String, String>,
    builtins: &[Builtin],
) -> Result<Documents, Error> {
    let symbols: HashMap<_, _> = builtins
        .iter()
        .filter(|builtin| !builtin.is_type || builtin.is_member)
        .filter(|builtin| !builtin.documentation.is_empty())
        .map(|builtin| (builtin.name.as_str(), builtin.documentation.as_str()))
        .collect();

    let mut documents = Documents::new();

    for (link, text) in guides {
        let text = text
            .strip_prefix("---\n")
            .and_then(|text| text.split_once("\n---\n"))
            .map_or(text.as_str(), |(_, text)| text);

        document(text, link, &symbols, &mut documents);
    }

    for (symbol, section) in IMPORTS {
        let document = documents
            .get(*section)
            .cloned()
            .ok_or_else(|| Error::Mismatch(format!("`{section}` does not exist anymore.")))?;

        documents.insert((*symbol).to_owned(), document);
    }

    documents.retain(|symbol, _| symbol.starts_with('@'));

    Ok(documents)
}

fn document(text: &str, link: &str, symbols: &HashMap<&str, &str>, documents: &mut Documents) {
    let sections = sections(text, link);

    for (index, section) in sections.iter().enumerate() {
        let end = sections
            .get(index + 1)
            .map_or(text.len(), |next| next.range.start);

        let body = text[section.range.end..end].trim();

        if body.is_empty() {
            continue;
        }

        let body = html(Parser::new_ext(body, OPTIONS));

        for name in &section.names {
            let symbol = symbols.get(name.as_str()).copied().unwrap_or(name);

            match documents.entry(symbol.to_owned()) {
                Entry::Vacant(entry) => {
                    entry.insert(Document::new(body.clone(), section.link.clone()));
                }

                Entry::Occupied(mut entry) => {
                    let known = &mut entry.get_mut().text;

                    if *known != body {
                        known.push('\n');
                        known.push_str(&body);
                    }
                }
            }
        }
    }
}

fn sections(text: &str, link: &str) -> Vec<Section> {
    let mut events = Parser::new_ext(text, OPTIONS).into_offset_iter();
    let mut heading = link.to_owned();

    let mut sections = vec![Section {
        range: 0..0,
        names: vec![heading.clone()],
        link: heading.clone(),
    }];

    let mut paragraph = None;

    while let Some((event, range)) = events.next() {
        match event {
            Event::Start(Tag::Heading { .. }) => {
                let title = content(&mut events, |end| matches!(end, TagEnd::Heading(_)));
                heading = format!("{link}#{}", slug(&title));

                sections.push(Section {
                    range,
                    names: vec![heading.clone()],
                    link: heading.clone(),
                });
            }

            Event::Start(Tag::CodeBlock(kind)) => {
                let code = content(&mut events, |end| matches!(end, TagEnd::CodeBlock));

                let names: Option<Vec<_>> = code
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .map(signature_name)
                    .collect();

                if matches!(kind, CodeBlockKind::Fenced(language) if language.is_empty())
                    && let Some(names) = names.filter(|names| !names.is_empty())
                {
                    sections.push(Section {
                        range,
                        names,
                        link: heading.clone(),
                    });
                }
            }

            Event::Start(Tag::Paragraph) => paragraph = Some(range),
            Event::End(TagEnd::Paragraph) => paragraph = None,

            Event::Code(code) => {
                if let Some(range) = &paragraph
                    && text[range.clone()].trim() == format!("`{code}`")
                    && let Some(name) = signature_name(&code)
                {
                    sections.push(Section {
                        range: range.clone(),
                        names: vec![name],
                        link: heading.clone(),
                    });
                }
            }

            _ => {}
        }
    }

    sections
}

fn content(events: &mut OffsetIter<'_>, is_end: impl Fn(TagEnd) -> bool) -> String {
    let mut content = String::new();

    for (event, _) in events {
        match event {
            Event::Text(text) | Event::Code(text) => content.push_str(&text),
            Event::End(end) if is_end(end) => break,
            _ => {}
        }
    }

    content
}

fn slug(title: &str) -> String {
    let title: String = title
        .chars()
        .filter(|character| {
            character.is_alphanumeric() || character.is_whitespace() || *character == '-'
        })
        .collect();

    title
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
}

fn signature_name(line: &str) -> Option<String> {
    let line = line.trim();
    let line = line.strip_prefix("function ").unwrap_or(line);

    let end = line
        .find(|character: char| {
            !character.is_ascii_alphanumeric() && !matches!(character, '_' | '.' | ':')
        })
        .unwrap_or(line.len());

    let name = line[..end].trim_end_matches(':');
    let rest = &line[name.len()..];

    let is_signature = rest.starts_with(['(', '<', ':']) || (rest.is_empty() && name.contains('.'));

    if !is_signature || !name.split(['.', ':']).all(is_name) {
        return None;
    }

    let name = name.replace(':', ".");

    match name.split_once('.') {
        Some((owner, member)) if TYPES.contains(&owner) => Some(format!("type.{member}")),
        _ => Some(name),
    }
}
