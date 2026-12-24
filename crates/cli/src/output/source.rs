use std::sync::{Arc, OnceLock};

use line_index::LineIndex;
use miette::{MietteError, MietteSpanContents, SourceCode, SourceSpan, SpanContents};

use super::highlighting::Highlighting;

#[derive(Debug)]
pub(crate) struct Source {
    pub(crate) name: String,
    text: Arc<str>,
    lines: LineIndex,
    highlighting: OnceLock<Highlighting>,
}

impl Source {
    pub(crate) fn new(name: String, text: Arc<str>) -> Self {
        Self {
            name,
            lines: LineIndex::new(&text),
            text,
            highlighting: OnceLock::new(),
        }
    }

    pub(crate) fn highlighting(&self) -> &Highlighting {
        self.highlighting
            .get_or_init(|| Highlighting::new(&self.text))
    }

    pub(crate) fn has_text(&self, text: &Arc<str>) -> bool {
        Arc::ptr_eq(&self.text, text)
    }

    pub(crate) fn position(&self, offset: usize) -> (usize, usize) {
        let line = self.line(offset);
        let before = &self.text[self.start(line)..self.text.floor_char_boundary(offset)];

        (line + 1, before.chars().count() + 1)
    }

    fn line(&self, offset: usize) -> usize {
        let offset = offset.min(self.text.len()) as u32;

        self.lines.line_col(offset.into()).line as usize
    }

    fn start(&self, line: usize) -> usize {
        self.lines
            .line(line as u32)
            .map_or(self.text.len(), |range| range.start().into())
    }
}

impl SourceCode for Source {
    fn read_span<'source>(
        &'source self,
        span: &SourceSpan,
        before: usize,
        after: usize,
    ) -> Result<Box<dyn SpanContents<'source> + 'source>, MietteError> {
        let first = self.line(span.offset()).saturating_sub(before + 1);
        let start = self.start(first);
        let end = self.start(self.line(span.offset() + span.len()) + after + 2);

        let contents = self.text.as_bytes()[start..end].read_span(
            &SourceSpan::new((span.offset() - start).into(), span.len()),
            before,
            after,
        )?;

        Ok(Box::new(MietteSpanContents::new_named(
            self.name.clone(),
            contents.data(),
            SourceSpan::new(
                (start + contents.span().offset()).into(),
                contents.span().len(),
            ),
            first + contents.line(),
            contents.column(),
            contents.line_count(),
        )))
    }
}
