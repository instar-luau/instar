use std::sync::Arc;

use instar_syntax::{File, Highlight, HighlightKind, highlights};
use line_index::LineIndex;

use miette::{
    SpanContents,
    highlighters::{BlankHighlighterState, Highlighter, HighlighterState},
};

use owo_colors::{Style, Styled};

use super::source::Source;

#[derive(Debug)]
pub(crate) struct Highlighting {
    highlights: Vec<Highlight>,
    lines: LineIndex,
}

impl Highlighting {
    pub(crate) fn new(text: &str) -> Self {
        let file = File::new(text);

        Self {
            highlights: highlights(&file),
            lines: file.lines().clone(),
        }
    }

    pub(crate) fn paint<'text>(
        &self,
        line: usize,
        offset: usize,
        text: &'text str,
        background: Style,
    ) -> Vec<Styled<&'text str>> {
        let Some(range) = self.lines.line(line as u32) else {
            return vec![background.style(text)];
        };

        let start = usize::from(range.start()) + offset;
        let end = start + text.len();

        let first = self
            .highlights
            .partition_point(|highlight| highlight.range.end <= start);

        let mut painted = Vec::new();
        let mut position = 0;

        for highlight in self.highlights[first..]
            .iter()
            .take_while(|highlight| highlight.range.start < end)
        {
            let begin = highlight.range.start.max(start) - start;
            let finish = highlight.range.end.min(end) - start;

            if position < begin {
                painted.push(background.style(&text[position..begin]));
            }

            painted.push(style(highlight.kind, background).style(&text[begin..finish]));
            position = finish;
        }

        if position < text.len() {
            painted.push(background.style(&text[position..]));
        }

        painted
    }
}

pub(crate) struct Painter(pub(crate) Option<Arc<Source>>);

impl Highlighter for Painter {
    fn start_highlighter_state<'painter>(
        &'painter self,
        contents: &dyn SpanContents<'_>,
    ) -> Box<dyn HighlighterState + 'painter> {
        match &self.0 {
            Some(source) => Box::new(Lines {
                highlighting: source.highlighting(),
                line: contents.line(),
            }),

            None => Box::new(BlankHighlighterState),
        }
    }
}

struct Lines<'source> {
    highlighting: &'source Highlighting,
    line: usize,
}

impl HighlighterState for Lines<'_> {
    fn highlight_line<'line>(&mut self, line: &'line str) -> Vec<Styled<&'line str>> {
        let painted = self.highlighting.paint(self.line, 0, line, Style::new());
        self.line += 1;

        painted
    }
}

fn style(kind: HighlightKind, background: Style) -> Style {
    match kind {
        HighlightKind::Keyword => background.magenta(),
        HighlightKind::String => background.green(),
        HighlightKind::Number | HighlightKind::Parameter => background.yellow(),
        HighlightKind::Comment => background.dimmed(),
        HighlightKind::Function | HighlightKind::Method => background.blue(),
        HighlightKind::Namespace => background.bright_blue(),
        HighlightKind::Type | HighlightKind::TypeParameter => background.cyan(),
        HighlightKind::Property => background.bright_cyan(),
        HighlightKind::Operator => background.bright_magenta(),
        HighlightKind::Attribute => background.yellow().bold(),
        HighlightKind::Variable => background,
    }
}
