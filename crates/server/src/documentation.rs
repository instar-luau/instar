use std::path::Path;

use instar_syntax::comments;
use instar_types::Declaration;
use pulldown_cmark::{CowStr, Event, Parser, Tag};

use super::{Error, Result, Snapshot, markup::Markup};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Article {
    pub(crate) text: String,

    pub(crate) parameters: Vec<(String, String)>,

    pub(crate) returns: Vec<String>,

    pub(crate) overloads: Vec<(String, String)>,
}

impl Article {
    pub(crate) fn find(
        snapshot: &Snapshot,
        path: &Path,
        symbol: &str,
        signature: &str,
        declaration: Option<&Declaration>,
    ) -> Result<Option<Self>> {
        let found = if signature.is_empty() {
            Self::read(snapshot, path, symbol)
        } else {
            let symbol = symbol
                .split_once("/overload/")
                .map_or(symbol, |(root, _)| root);

            let found = Self::read(snapshot, path, symbol);

            let overload = found.as_ref().and_then(|article| {
                article
                    .overloads
                    .iter()
                    .find(|(known, _)| known == signature)
            });

            match overload {
                Some((_, symbol)) => Self::read(snapshot, path, symbol),
                None => found,
            }
        };

        if found.is_some() {
            return Ok(found);
        }

        let Some(declaration) = declaration else {
            return Ok(None);
        };

        let Some(range) = snapshot.current(declaration)? else {
            return Ok(None);
        };

        let file = snapshot.project.file(&declaration.path)?;

        Ok(comments(&file, range.start).map(|text| Self::parse(&text)))
    }

    pub(crate) fn read(snapshot: &Snapshot, path: &Path, symbol: &str) -> Option<Self> {
        if symbol.is_empty() {
            return None;
        }

        let look_up = |symbol: &str| {
            snapshot
                .library
                .documentation(&snapshot.project, path, symbol)
                .unwrap_or_else(|error| {
                    tracing::warn!("{}", Error::failed(&error));

                    None
                })
        };

        let resolve = |symbol: String| {
            if symbol.starts_with('@') && symbol.contains('/') && !symbol.contains('\n') {
                look_up(&symbol).map_or_default(|found| found.text)
            } else {
                symbol
            }
        };

        let found = look_up(symbol)?;

        Some(Self {
            text: found.text,
            parameters: found
                .parameters
                .into_iter()
                .map(|parameter| (parameter.name, resolve(parameter.symbol)))
                .collect(),
            returns: found.returns.into_iter().map(resolve).collect(),
            overloads: found.overloads.into_iter().collect(),
        })
    }

    pub(crate) fn parse(text: &str) -> Self {
        let mut blocks = Parser::new(text)
            .into_offset_iter()
            .filter_map(|(event, range)| {
                matches!(event, Event::Start(Tag::CodeBlock(_))).then_some(range)
            })
            .peekable();

        let mut article = Self::default();
        let mut lines = Vec::new();
        let mut offset = 0;

        for line in text.split_inclusive('\n') {
            while blocks.peek().is_some_and(|block| block.end <= offset) {
                blocks.next();
            }

            offset += line.len();

            let is_code = blocks.peek().is_some_and(|block| block.start < offset);
            let line = line.trim_end_matches('\n');
            let content = line.trim_start();

            let (tag, content) = content
                .split_once(char::is_whitespace)
                .map_or((content, ""), |(tag, content)| (tag, content.trim()));

            match tag {
                _ if is_code => lines.push(CowStr::from(line)),

                "@param" if !content.is_empty() => {
                    let (name, text) = content
                        .split_once(char::is_whitespace)
                        .unwrap_or((content, ""));

                    article
                        .parameters
                        .push((name.to_owned(), text.trim().to_owned()));
                }

                "@return" | "@returns" if !content.is_empty() => {
                    article.returns.push(content.to_owned());
                }

                "@within" | "@method" | "@function" | "@class" | "@interface" => {}

                tag if tag.starts_with('@') => {
                    lines.push(format!("`{tag}` {content}").trim_end().to_owned().into());
                }

                _ => lines.push(line.into()),
            }
        }

        lines.join("\n").trim().clone_into(&mut article.text);

        article
    }

    pub(crate) fn parameter(&self, name: &str, position: usize) -> Option<&str> {
        self.parameters
            .iter()
            .find(|(known, _)| known == name)
            .or_else(|| self.parameters.get(position))
            .map(|(_, text)| text.as_str())
            .filter(|text| !text.is_empty())
    }

    pub(crate) fn summary(&self, markup: Markup) -> String {
        markup.text(&self.text)
    }

    pub(crate) fn render(&self, is_method: bool, markup: Markup) -> String {
        let (text, link) = match self.text.rsplit_once("\n\n[Learn more](") {
            Some((text, link)) => (text, format!("[Learn more]({link}")),
            None => (self.text.as_str(), String::new()),
        };

        let parameters: Vec<_> = self
            .parameters
            .iter()
            .enumerate()
            .filter(|(index, (name, text))| {
                let is_receiver = is_method && *index == 0 && name == "self";

                !text.is_empty() && !is_receiver
            })
            .map(|(_, (name, text))| format!("- `{name}` \u{2014} {text}"))
            .collect();

        let mut returns: Vec<&str> = Vec::new();

        for text in &self.returns {
            if !text.is_empty() && !returns.contains(&text.as_str()) {
                returns.push(text);
            }
        }

        let mut sections = vec![text.to_owned()];

        if !parameters.is_empty() {
            sections.push("### Parameters".to_owned());
            sections.push(parameters.join("\n"));
        }

        if !returns.is_empty() {
            sections.push("### Returns".to_owned());
            sections.extend(returns.into_iter().map(ToOwned::to_owned));
        }

        sections.push(link);
        sections.retain(|section| !section.is_empty());

        markup.text(&sections.join("\n\n"))
    }
}

pub(crate) fn name(symbol: &str) -> Option<String> {
    let symbol = symbol
        .split_once("/overload/")
        .map_or(symbol, |(root, _)| root);

    let (_, symbol) = symbol.strip_prefix('@')?.split_once('/')?;
    let (kind, name) = symbol.split_once('/')?;

    match kind {
        "global" | "globaltype" => Some(name.to_owned()),
        "enum" => Some(format!("Enum.{name}")),
        _ => None,
    }
}
