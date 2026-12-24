use std::fmt;

use htmd::{Element, HtmlToMarkdown, element_handler::Handlers};

use pulldown_cmark::{
    CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, html::push_html,
};

use pulldown_cmark_to_cmark::cmark;
use reqwest::Url;

pub(crate) const OPTIONS: Options = Options::ENABLE_TABLES.union(Options::ENABLE_STRIKETHROUGH);

const REFERENCE: &str = "https://create.roblox.com/docs/reference/engine";

#[derive(Debug)]
pub(crate) struct Unwritable(String);

impl fmt::Display for Unwritable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

pub(crate) fn html<'text>(events: impl Iterator<Item = Event<'text>>) -> String {
    let mut output = String::new();
    push_html(&mut output, events);

    output
}

pub(crate) fn render(text: &str) -> String {
    let mut events = Vec::new();

    for event in Parser::new_ext(text, OPTIONS) {
        match event {
            Event::Code(code) => refer(&code, &mut events),

            Event::Start(mut tag) => {
                if let Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } = &mut tag {
                    let end = dest_url.find(['?', '#']).unwrap_or(dest_url.len());

                    if let Some(page) = dest_url[..end].strip_suffix(".md") {
                        *dest_url = format!("{page}{}", &dest_url[end..]).into();
                    }
                }

                events.push(Event::Start(tag));
            }

            _ => events.push(event),
        }
    }

    html(events.into_iter())
}

fn refer(code: &str, events: &mut Vec<Event<'_>>) {
    let (target, label) = code
        .split_once('|')
        .map_or((code, None), |(target, label)| (target, Some(label)));

    let page = target.split_once('.').and_then(|(kind, name)| {
        let category = match kind {
            "Class" => "classes",
            "Datatype" => "datatypes",
            "Enum" => "enums",
            "Library" => "libraries",
            "Global" => "globals",
            _ => return None,
        };

        Some((category, name))
    });

    let Some((category, name)) = page else {
        events.push(Event::Code(code.to_owned().into()));

        return;
    };

    let is_linked = label != Some("no-link");
    let display = label.filter(|_| is_linked).unwrap_or(name).to_owned();

    let page = name.split_once(['.', ':']).map_or_else(
        || name.to_owned(),
        |(owner, member)| format!("{owner}#{}", member.trim_end_matches("()")),
    );

    if is_linked {
        events.push(Event::Start(link(format!("{REFERENCE}/{category}/{page}"))));
    }

    events.push(Event::Code(display.into()));

    if is_linked {
        events.push(Event::End(TagEnd::Link));
    }
}

pub(crate) fn write(
    text: &str,
    base: &str,
    sample: &str,
    address: &str,
) -> Result<String, Unwritable> {
    let mut parts = vec![convert(text, Url::parse(base).ok().as_ref())?];

    if !sample.is_empty() {
        let newline = if sample.ends_with('\n') { "" } else { "\n" };

        parts.push(serialize(&[
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced("luau".into()))),
            Event::Text(format!("{sample}{newline}").into()),
            Event::End(TagEnd::CodeBlock),
        ])?);
    }

    if let Some(address) = web_address(address, None) {
        parts.push(serialize(&[
            Event::Start(link(address.to_string())),
            Event::Text("Learn more".into()),
            Event::End(TagEnd::Link),
        ])?);
    }

    parts.retain(|part| !part.is_empty());

    Ok(parts.join("\n\n"))
}

fn convert(text: &str, base: Option<&Url>) -> Result<String, Unwritable> {
    let superscript = |handlers: &dyn Handlers, element: &Element<'_>| {
        let content = handlers.walk_children_content(element.node, element.context);

        Some(format!("^({content})").into())
    };

    let markdown = HtmlToMarkdown::builder()
        .skip_tags(vec!["script", "style"])
        .add_handler(vec!["sup"], superscript)
        .build()
        .convert(text)
        .map_err(|error| Unwritable(error.to_string()))?;

    let mut events = Vec::new();
    let mut unresolved = Vec::new();

    for event in Parser::new_ext(&markdown, OPTIONS) {
        match event {
            Event::Start(mut tag) => {
                if let Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } = &mut tag {
                    if let Some(address) = web_address(dest_url, base) {
                        *dest_url = address.to_string().into();
                        unresolved.push(None);
                    } else {
                        unresolved.push(Some(format!(" ({dest_url})")));
                        continue;
                    }
                }

                events.push(Event::Start(tag));
            }

            Event::End(TagEnd::Link | TagEnd::Image) => {
                events.push(match unresolved.pop().flatten() {
                    Some(address) => Event::Text(address.into()),
                    None => event,
                });
            }

            Event::Html(_) | Event::InlineHtml(_) => {}
            _ => events.push(event),
        }
    }

    serialize(&events)
}

fn link(address: impl Into<CowStr<'static>>) -> Tag<'static> {
    Tag::Link {
        link_type: LinkType::Inline,
        dest_url: address.into(),
        title: "".into(),
        id: "".into(),
    }
}

fn web_address(address: &str, base: Option<&Url>) -> Option<Url> {
    if address.is_empty() {
        return None;
    }

    Url::parse(address)
        .ok()
        .or_else(|| base?.join(address).ok())
        .filter(|address| matches!(address.scheme(), "http" | "https"))
}

fn serialize(events: &[Event<'_>]) -> Result<String, Unwritable> {
    let mut output = String::new();

    cmark(events.iter(), &mut output, OPTIONS).map_err(|error| Unwritable(error.to_string()))?;

    let breaks: Vec<_> = Parser::new_ext(&output, OPTIONS)
        .into_offset_iter()
        .filter(|(event, _)| matches!(event, Event::HardBreak))
        .map(|(_, range)| range)
        .collect();

    for range in breaks.into_iter().rev() {
        output.replace_range(range, "\\\n");
    }

    Ok(output.trim().to_owned())
}
