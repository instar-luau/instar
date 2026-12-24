use std::ops::Range;

use unicode_width::UnicodeWidthStr;
use vermis::tree::TokenIndex;

pub(crate) const BREAK: u64 = 1 << 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Layout {
    Fit,
    Hug,
    Table,
    Return,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Nesting {
    Broken,
    Continuation,
    Always,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Step {
    Token(TokenIndex),
    Comment(u32),
    Text(u32),
    Verbatim(u32),
    Comma,
    Space,
    Soft(bool),
    Line(bool),
    Force,
    Group(Layout, u32),
    Indent(Nesting, u32),
    Value(u32),
    Targets(u32),
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Targets {
    pub(crate) continuation: usize,
    pub(crate) values: usize,
    pub(crate) end: usize,
}

#[derive(Debug)]
pub(crate) struct Document {
    pub(crate) steps: Vec<Step>,
    pub(crate) texts: Vec<String>,
    pub(crate) targets: Vec<Targets>,
    offsets: Vec<u64>,
    width: u64,
    tab: usize,
}

impl Document {
    pub(crate) fn new(tokens: usize, tab: usize) -> Self {
        Self {
            steps: Vec::with_capacity(tokens * 2),
            texts: Vec::new(),
            targets: Vec::new(),
            offsets: Vec::with_capacity(tokens * 2),
            width: 0,
            tab,
        }
    }

    pub(crate) fn push(&mut self, step: Step, width: u64) {
        self.steps.push(step);
        self.offsets.push(self.width);
        self.width += width;
    }

    pub(crate) fn space(&mut self) {
        self.push(Step::Space, 1);
    }

    pub(crate) fn soft(&mut self, is_spaced: bool) {
        self.push(Step::Soft(is_spaced), u64::from(is_spaced));
    }

    pub(crate) fn line(&mut self, has_blank: bool) {
        self.push(Step::Line(has_blank), BREAK);
    }

    pub(crate) fn text(&mut self, text: String) {
        let width = self.measure(&text);
        self.push(Step::Text(self.texts.len() as u32), width);
        self.texts.push(text);
    }

    pub(crate) fn len(&self) -> usize {
        self.steps.len()
    }

    pub(crate) fn width(&self, range: Range<usize>) -> u64 {
        self.offset(range.end) - self.offset(range.start)
    }

    pub(crate) fn measure(&self, text: &str) -> u64 {
        let lines = text.matches('\n').count() as u64;

        columns(text, self.tab) as u64 + lines * BREAK
    }

    fn offset(&self, position: usize) -> u64 {
        self.offsets.get(position).copied().unwrap_or(self.width)
    }
}

pub(crate) fn columns(text: &str, tab: usize) -> usize {
    if text.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
        return text.len();
    }

    text.split('\t').map(UnicodeWidthStr::width).sum::<usize>() + text.matches('\t').count() * tab
}
