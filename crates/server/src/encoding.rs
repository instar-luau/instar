use std::ops::Range;

use gen_lsp_types::{Position, Range as Span};
use line_index::{LineIndex, TextSize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Encoding {
    Bytes,

    #[default]
    Units,

    Scalars,
}

impl Encoding {
    pub(crate) fn negotiate(capabilities: &Value) -> Self {
        capabilities
            .pointer("/general/positionEncodings")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find_map(|name| {
                [Self::Bytes, Self::Units, Self::Scalars]
                    .into_iter()
                    .find(|encoding| name.as_str() == Some(encoding.name()))
            })
            .unwrap_or_default()
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Bytes => "utf-8",
            Self::Units => "utf-16",
            Self::Scalars => "utf-32",
        }
    }

    pub(crate) fn measure(self, text: &str) -> u32 {
        let length = match self {
            Self::Bytes => text.len(),
            Self::Units => text.encode_utf16().count(),
            Self::Scalars => text.chars().count(),
        };

        length as u32
    }

    pub(crate) fn position(self, text: &str, lines: &LineIndex, offset: usize) -> Position {
        let offset = text.floor_char_boundary(offset);
        let place = lines.line_col(TextSize::from(offset as u32));

        Position {
            line: place.line,
            character: self.measure(&text[offset - place.col as usize..offset]),
        }
    }

    pub(crate) fn range(self, text: &str, lines: &LineIndex, range: &Range<usize>) -> Span {
        Span {
            start: self.position(text, lines, range.start),
            end: self.position(text, lines, range.end),
        }
    }

    pub(crate) fn offset(self, text: &str, lines: &LineIndex, position: Position) -> usize {
        let Some(line) = lines.line(position.line) else {
            return text.len();
        };

        let start = usize::from(line.start());
        let content = text[start..usize::from(line.end())].trim_end_matches(['\r', '\n']);
        let mut remaining = position.character;

        for (index, character) in content.char_indices() {
            let length = match self {
                Self::Bytes => character.len_utf8(),
                Self::Units => character.len_utf16(),
                Self::Scalars => 1,
            };

            let Some(rest) = remaining.checked_sub(length as u32) else {
                return start + index;
            };

            remaining = rest;
        }

        start + content.len()
    }

    pub(crate) fn bytes(self, text: &str, lines: &LineIndex, span: Span) -> Range<usize> {
        let start = self.offset(text, lines, span.start);

        start..self.offset(text, lines, span.end).max(start)
    }
}
