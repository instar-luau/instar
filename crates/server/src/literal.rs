use std::ops::Range;

use instar_syntax::{File, quoted};
use vermis::token::{Token, TokenKind};

pub(crate) struct Literal {
    pub(crate) range: Range<usize>,
    pub(crate) is_path: bool,
    quote: Option<char>,
}

impl Literal {
    pub(crate) fn at(file: &File, offset: usize) -> Option<Self> {
        let tokens = &file.tree().tokens;
        let range = |token: &Token| file.range(token.span());
        let index = tokens.partition_point(|token| range(token).end < offset);
        let token = tokens.get(index)?;
        let span = range(token);
        let text = &file.text()[span.clone()];
        let quote = text.chars().next()?;

        let content = match token.kind {
            TokenKind::QuotedString | TokenKind::InterpolatedStringSimple => {
                span.start + 1..span.end - 1
            }

            TokenKind::RawString => {
                let width = 2 + text[1..].bytes().take_while(|byte| *byte == b'=').count();

                span.start + width..span.end - width
            }

            TokenKind::MalformedString if matches!(quote, '"' | '\'' | '`') => {
                span.start + 1..offset.max(span.start + 1)
            }

            _ => return None,
        };

        if offset < content.start || offset > content.end {
            return None;
        }

        Some(Self {
            range: content,
            is_path: is_path(file, index),
            quote: (token.kind != TokenKind::RawString).then_some(quote),
        })
    }

    pub(crate) fn escape(&self, text: &str) -> String {
        let Some(quote) = self.quote else {
            return text.to_owned();
        };

        let quoted = quoted(text);
        let content = &quoted[1..quoted.len() - 1];

        if quote == '"' {
            return content.to_owned();
        }

        let mut escaped = content
            .replace("\\\"", "\"")
            .replace(quote, &format!("\\{quote}"));

        if quote == '`' {
            escaped = escaped.replace('{', "\\{");
        }

        escaped
    }
}

fn is_path(file: &File, string: usize) -> bool {
    let names = file.names();

    let text = |index: usize| {
        file.tree()
            .tokens
            .get(index)
            .map(|token| &file.text()[file.range(token.span())])
    };

    let mut before = (0..string).rev().filter_map(text).peekable();
    before.next_if_eq(&"(");

    before.next() == Some("require")
        && !matches!(before.next(), Some("." | ":" | "function"))
        && !names.bindings().any(|(_, binding)| {
            binding
                .name
                .is_some_and(|name| &file.text()[file.node(name)] == "require")
        })
}
