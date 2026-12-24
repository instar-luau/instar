use std::ops::Range;

use vermis::{
    token::{Token, TokenKind},
    tree::{NodeIndex, TokenIndex, Tree},
};

use crate::{
    Options,
    document::{Document, Layout, Nesting, Step},
    imports::Imports,
    quote::quote,
};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Place {
    Open,
    Between,
    Close,
    Whole,
}

impl Place {
    fn opens(self) -> bool {
        matches!(self, Self::Open | Self::Whole)
    }

    fn closes(self) -> bool {
        matches!(self, Self::Close | Self::Whole)
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Gap {
    Tight,
    Space,
    Soft(Place, bool),
    Line(Place),
}

impl Gap {
    fn place(self) -> Place {
        match self {
            Self::Tight | Self::Space => Place::Between,
            Self::Soft(place, _) | Self::Line(place) => place,
        }
    }
}

pub(crate) struct Builder<'file> {
    pub(crate) tree: &'file Tree<'file>,
    pub(crate) options: &'file Options,
    pub(crate) imports: &'file Imports<'file>,
    pub(crate) regions: &'file [Range<usize>],
    pub(crate) document: Document,
    pub(crate) operands: Vec<NodeIndex>,
    pub(crate) token: usize,
    pub(crate) comment: usize,
    pub(crate) region: usize,
    text: &'file str,
    pub(crate) is_done: bool,
}

impl<'file> Builder<'file> {
    pub(crate) fn new(
        text: &'file str,
        tree: &'file Tree<'file>,
        options: &'file Options,
        imports: &'file Imports<'file>,
        regions: &'file [Range<usize>],
    ) -> Self {
        Self {
            text,
            tree,
            options,
            imports,
            regions,
            document: Document::new(tree.tokens.len(), options.indent_width.get()),
            operands: Vec::new(),
            token: 0,
            comment: 0,
            region: 0,
            is_done: false,
        }
    }

    pub(crate) fn build(mut self) -> Document {
        self.node(self.tree.root());

        self.document
    }

    pub(crate) fn current(&self) -> Token {
        self.tree.tokens[self.token]
    }

    pub(crate) fn text(&self, token: Token) -> &'file str {
        &self.text[token.span().start..token.span().end]
    }

    pub(crate) fn is_at_region(&self) -> bool {
        self.regions
            .get(self.region)
            .is_some_and(|region| region.start <= self.current().span().start)
    }

    fn next(&self) -> usize {
        let start = self.current().span().start;

        self.regions
            .get(self.region)
            .map_or(start, |region| region.start.min(start))
    }

    pub(crate) fn next_comment(&self) -> Option<Token> {
        let next = self.next();

        self.tree
            .comments
            .get(self.comment)
            .copied()
            .filter(|comment| comment.span().start < next)
    }

    fn lines_before(&self, offset: usize) -> usize {
        let before = &self.text[..offset];
        let code = before.trim_ascii_end();
        let lines = before[code.len()..].bytes().filter(|byte| *byte == b'\n');

        lines.take(2).count().max(usize::from(code.is_empty()))
    }

    pub(crate) fn has_blank(&self) -> bool {
        let next = self
            .next_comment()
            .map_or_else(|| self.next(), |comment| comment.span().start);

        self.lines_before(next) > 1
    }

    pub(crate) fn is_commented(&self, inner: NodeIndex) -> bool {
        if self.tree.comments.is_empty() {
            return false;
        }

        let Range { start, end } = self.tree.node(inner).tokens();

        !self.tree.leading(start).is_empty() || !self.tree.leading(end).is_empty()
    }

    pub(crate) fn is_bare(&self) -> bool {
        self.tree.comments.is_empty()
            || self.is_done
            || self
                .tree
                .leading(TokenIndex::new(self.token + 1))
                .is_empty()
    }

    pub(crate) fn gap(&mut self, gap: Gap) -> bool {
        if self.is_done {
            return false;
        }

        if self.next_comment().is_some() {
            return self.comments(gap);
        }

        let is_inline = self.is_at_region() && self.lines_before(self.next()) == 0;

        match gap {
            Gap::Tight => {}

            Gap::Soft(..) | Gap::Line(_) if is_inline => {
                if self.next() > 0 {
                    self.document.space();
                }
            }

            Gap::Space => self.document.space(),
            Gap::Soft(_, is_spaced) => self.document.soft(is_spaced),

            Gap::Line(place) => {
                let has_blank = place == Place::Between && self.has_blank();
                self.document.line(has_blank);
            }
        }

        false
    }

    fn comments(&mut self, gap: Gap) -> bool {
        let next = self.next();
        let mut is_broken = false;
        let mut is_first = true;
        let mut ends_line = false;

        while let Some(comment) = self.next_comment() {
            let span = comment.span();
            let lines = self.lines_before(span.start).max(usize::from(ends_line));

            if lines > 0 {
                let has_blank = lines > 1 && !(is_first && gap.place().opens());
                self.document.line(has_blank);
                is_broken = true;
            } else if is_first
                && let Gap::Soft(place, is_spaced) = gap
                && (place.opens()
                    || place == Place::Between
                        && comment.kind == TokenKind::BlockComment
                        && !self.text[span.end..next].contains('\n'))
            {
                self.document.soft(is_spaced);
            } else {
                self.document.space();
            }

            self.push_comment();
            ends_line = comment.kind == TokenKind::Comment;
            is_first = false;
        }

        let lines = if matches!(gap, Gap::Tight | Gap::Space) {
            usize::from(ends_line)
        } else {
            self.lines_before(next).max(usize::from(ends_line))
        };

        if lines > 0 || matches!(gap, Gap::Line(_)) {
            self.document.line(lines > 1 && !gap.place().closes());

            return true;
        }

        match gap {
            Gap::Soft(place, is_spaced) if place.closes() => self.document.soft(is_spaced),
            Gap::Tight if matches!(self.text(self.current()), "," | ";") => {}
            _ => self.document.space(),
        }

        is_broken
    }

    pub(crate) fn push_comment(&mut self) {
        let text = self.text(self.tree.comments[self.comment]);

        let width = self.document.measure(text.trim_end());

        self.document
            .push(Step::Comment(self.comment as u32), width);

        self.comment += 1;
    }

    pub(crate) fn token(&mut self) {
        if self.is_done {
            return;
        }

        if self.next_comment().is_some() {
            self.comments(Gap::Tight);
        }

        let token = self.current();
        let text = self.text(token);
        let step = Step::Token(TokenIndex::new(self.token));
        self.token += 1;

        match token.kind {
            TokenKind::Name | TokenKind::Number | TokenKind::Keyword(_) | TokenKind::Symbol(_) => {
                self.document.push(step, text.len() as u64);
            }

            TokenKind::QuotedString if let Some(text) = quote(text, self.options.quotes) => {
                self.document.text(text);
            }

            _ => {
                let width = self.document.measure(text);
                self.document.push(step, width);
            }
        }
    }

    pub(crate) fn space(&mut self) -> bool {
        self.gap(Gap::Space)
    }

    pub(crate) fn comma(&mut self) -> bool {
        if self.is_done {
            return false;
        }

        let is_broken = self
            .next_comment()
            .is_some_and(|comment| comment.kind == TokenKind::BlockComment)
            && self.gap(Gap::Tight);

        self.document.push(Step::Comma, 1);
        self.token += 1;

        is_broken
    }

    pub(crate) fn verbatim(&mut self) {
        let index = self.region;
        let end = self.regions[index].end;
        self.region += 1;

        let width = self
            .document
            .measure(&self.text[self.regions[index].clone()]);

        self.document.push(Step::Verbatim(index as u32), width);

        self.token = self
            .tree
            .tokens
            .partition_point(|token| token.span().start < end)
            .min(self.tree.tokens.len() - 1);

        self.comment = self
            .tree
            .comments
            .partition_point(|comment| comment.span().start < end);

        self.is_done = end == self.text.len() && self.regions[index].start < end;

        if self
            .comment
            .checked_sub(1)
            .is_some_and(|last| self.tree.comments[last].span().end == end)
        {
            self.document.line(false);
        }
    }

    pub(crate) fn group(&mut self, layout: Layout, content: impl FnOnce(&mut Self)) {
        let start = self.document.len();
        self.document.push(Step::Group(layout, 0), 0);
        content(self);
        self.document.steps[start] = Step::Group(layout, self.document.len() as u32);
    }

    pub(crate) fn hug(&mut self, content: impl FnOnce(&mut Self) -> bool) {
        let start = self.document.len();
        self.document.push(Step::Group(Layout::Hug, 0), 0);

        let layout = if content(self) {
            Layout::Fit
        } else {
            Layout::Hug
        };

        self.document.steps[start] = Step::Group(layout, self.document.len() as u32);
    }

    pub(crate) fn indent<Output>(
        &mut self,
        nesting: Nesting,
        content: impl FnOnce(&mut Self) -> Output,
    ) -> Output {
        let start = self.document.len();
        self.document.push(Step::Indent(nesting, 0), 0);
        let output = content(self);
        self.document.steps[start] = Step::Indent(nesting, self.document.len() as u32);

        output
    }
}
