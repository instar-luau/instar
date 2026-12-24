use std::fmt::Write as _;

use gen_lsp_types::{MarkupContent, MarkupKind};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde_json::Value;

use super::Client;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Markup {
    Markdown,
    Plain,
}

impl Markup {
    pub(crate) fn negotiate(client: &Client, pointer: &str) -> Self {
        client
            .capability(pointer)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find_map(|kind| match kind.as_str() {
                Some("markdown") => Some(Self::Markdown),
                Some("plaintext") => Some(Self::Plain),
                _ => None,
            })
            .unwrap_or(Self::Plain)
    }

    pub(crate) fn code(self, code: &str) -> String {
        if self == Self::Plain {
            return code.to_owned();
        }

        let mut fence = "```".to_owned();

        while code.contains(&fence) {
            fence.push('`');
        }

        format!("{fence}luau\n{code}\n{fence}")
    }

    pub(crate) fn bold(self, text: &str) -> String {
        match self {
            Self::Markdown => format!("**{text}**"),
            Self::Plain => text.to_owned(),
        }
    }

    pub(crate) fn text(self, markdown: &str) -> String {
        match self {
            Self::Markdown => markdown.to_owned(),
            Self::Plain => plain(markdown),
        }
    }

    pub(crate) fn join(self, sections: &[String]) -> String {
        let sections: Vec<_> = sections
            .iter()
            .filter(|section| !section.is_empty())
            .map(String::as_str)
            .collect();

        sections.join(match self {
            Self::Markdown => "\n\n---\n\n",
            Self::Plain => "\n\n",
        })
    }

    pub(crate) fn content(self, value: String) -> MarkupContent {
        MarkupContent {
            kind: match self {
                Self::Markdown => MarkupKind::Markdown,
                Self::Plain => MarkupKind::PlainText,
            },
            value,
        }
    }
}

fn plain(markdown: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;

    let mut output = String::new();
    let mut lists = Vec::new();
    let mut links = Vec::new();

    for event in Parser::new_ext(markdown, options) {
        match event {
            Event::Text(text) | Event::Code(text) => output.push_str(&text),
            Event::SoftBreak | Event::HardBreak => output.push('\n'),
            Event::Start(Tag::List(start)) => lists.push(start),

            Event::End(TagEnd::List(_)) => {
                lists.pop();

                if lists.is_empty() {
                    output.push('\n');
                }
            }

            Event::Start(Tag::Item) => {
                break_line(&mut output);
                output.push_str(&"  ".repeat(lists.len().saturating_sub(1)));

                if let Some(Some(number)) = lists.last_mut() {
                    write!(output, "{number}. ").expect("writing to a string failed");

                    *number += 1;
                } else {
                    output.push_str("- ");
                }
            }

            Event::End(TagEnd::Item | TagEnd::TableHead | TagEnd::TableRow) => {
                break_line(&mut output);
            }

            Event::End(TagEnd::TableCell) => output.push('\t'),

            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                links.push((output.len(), dest_url));
            }

            Event::End(TagEnd::Link | TagEnd::Image) => {
                let Some((start, address)) = links.pop() else {
                    continue;
                };

                if output.len() == start {
                    output.push_str(&address);
                } else if output[start..] != *address {
                    write!(output, " ({address})").expect("writing to a string failed");
                }
            }

            Event::TaskListMarker(is_done) => {
                output.push_str(if is_done { "[x] " } else { "[ ] " });
            }

            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::BlockQuote(_)
                | TagEnd::CodeBlock
                | TagEnd::Table,
            )
            | Event::Rule => {
                break_line(&mut output);

                if !output.ends_with("\n\n") {
                    output.push('\n');
                }
            }

            _ => {}
        }
    }

    output.trim_end().to_owned()
}

fn break_line(output: &mut String) {
    output.truncate(output.trim_end_matches('\t').len());

    if !output.is_empty() && !output.ends_with('\n') {
        output.push('\n');
    }
}
