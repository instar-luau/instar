use std::{iter, ops::Range};

use vermis::{token::TokenKind, tree::Tree};

use super::{
    Indentation, LineEnding, Options,
    document::{BREAK, Document, Layout, Nesting, Step, Targets, columns},
};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Mode {
    Hug,
    Broken,
}

#[derive(Clone, Copy)]
struct Frame {
    end: usize,
    mode: Mode,
    indentation: usize,
    is_fresh: bool,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Gap {
    None,
    Space,
    Line,
    Blank,
}

#[derive(Clone, Copy)]
struct Scan {
    position: usize,
    column: usize,
    flat_until: usize,
    end: usize,
}

pub(crate) struct Printer<'file> {
    text: &'file str,
    tree: &'file Tree<'file>,
    regions: &'file [Range<usize>],
    options: &'file Options,
    document: &'file Document,
    frames: Vec<Frame>,
    output: String,
    start: usize,
    column: usize,
    gap: Gap,
}

impl<'file> Printer<'file> {
    pub(crate) fn new(
        text: &'file str,
        tree: &'file Tree<'file>,
        regions: &'file [Range<usize>],
        options: &'file Options,
        document: &'file Document,
        mut output: String,
    ) -> Self {
        output.reserve(text.len() + text.len() / 8);

        Self {
            text,
            tree,
            regions,
            options,
            document,
            frames: Vec::new(),
            start: output.len(),
            output,
            column: 0,
            gap: Gap::None,
        }
    }

    pub(crate) fn print(mut self) -> String {
        self.frames.push(Frame {
            end: usize::MAX,
            mode: Mode::Broken,
            indentation: 0,
            is_fresh: true,
        });

        let mut position = 0;

        while let Some(step) = self.document.steps.get(position).copied() {
            while self.frame().end == position {
                self.frames.pop();
            }

            position += 1;

            match step {
                Step::Soft(_) if self.frame().mode == Mode::Broken => self.widen(Gap::Line),

                Step::Group(layout, end) => {
                    let end = end as usize;

                    if let Some(mode) = self.mode(layout, position, end) {
                        self.enter(end, mode, 0);
                    } else {
                        self.flat(position..end);
                        position = end;
                    }
                }

                Step::Indent(nesting, end) => {
                    let Frame { mode, is_fresh, .. } = self.frame();

                    let should_indent = match nesting {
                        Nesting::Always => true,
                        Nesting::Broken => mode == Mode::Broken,
                        Nesting::Continuation => mode == Mode::Broken && !is_fresh,
                    };

                    let mode = if nesting == Nesting::Always {
                        Mode::Broken
                    } else {
                        mode
                    };

                    self.nest(end as usize, mode, should_indent, is_fresh);
                }

                Step::Value(end) => {
                    let end = end as usize;

                    let fits = self.reaches(Scan {
                        position,
                        column: self.next_column(),
                        flat_until: end,
                        end,
                    });

                    if !fits {
                        self.widen(Gap::Line);
                        self.enter(end, Mode::Broken, 1);
                    }
                }

                Step::Targets(index) => position = self.targets(position, index),
                _ => self.write(position - 1),
            }
        }

        self.output
    }

    fn frame(&self) -> Frame {
        *self.frames.last().expect("root frame")
    }

    fn enter(&mut self, end: usize, mode: Mode, levels: usize) {
        self.frames.push(Frame {
            end,
            mode,
            indentation: self.frame().indentation + levels,
            is_fresh: self.is_fresh(),
        });
    }

    fn nest(&mut self, end: usize, mode: Mode, should_indent: bool, is_fresh: bool) {
        self.frames.push(Frame {
            end,
            mode,
            indentation: self.frame().indentation + usize::from(should_indent),
            is_fresh,
        });
    }

    fn targets(&mut self, position: usize, index: u32) -> usize {
        let Targets {
            continuation,
            values,
            end,
        } = self.document.targets[index as usize];

        let width = self.document.width(position..values);

        if self.next_column() as u64 + width <= self.options.width.get() as u64 {
            self.flat(position..values);

            return values;
        }

        let outer = self.frame();
        self.enter(end, Mode::Broken, 1);

        self.frames.push(Frame {
            end: continuation,
            mode: Mode::Broken,
            is_fresh: false,
            ..outer
        });

        position
    }

    fn mode(&self, layout: Layout, position: usize, end: usize) -> Option<Mode> {
        if layout == Layout::Hug && self.frame().mode == Mode::Hug {
            return Some(Mode::Hug);
        }

        let column = self.next_column();

        if self.fits(position..end, column, 0) {
            None
        } else if layout == Layout::Hug && self.hugs(position..end, column) {
            Some(Mode::Hug)
        } else {
            Some(Mode::Broken)
        }
    }

    fn margin(&self) -> usize {
        self.frame().indentation * self.options.indent_width.get()
    }

    fn is_fresh(&self) -> bool {
        self.gap >= Gap::Line || self.output.len() == self.start
    }

    fn next_column(&self) -> usize {
        if self.is_fresh() {
            self.margin()
        } else {
            self.column + usize::from(self.gap == Gap::Space)
        }
    }

    fn fits(&self, range: Range<usize>, column: usize, flat_until: usize) -> bool {
        let column = column as u64 + self.document.width(range.clone());

        column <= self.options.width.get() as u64
            && self.reaches(Scan {
                position: range.end,
                column: column as usize,
                flat_until,
                end: usize::MAX,
            })
    }

    fn hugs(&self, range: Range<usize>, mut column: usize) -> bool {
        let limit = self.options.width.get();
        let margin = self.margin();
        let mut position = range.start;
        let mut space = 0;

        while position < range.end {
            let step = self.document.steps[position];
            let width = self.document.width(position..position + 1);
            position += 1;

            match step {
                Step::Token(_) | Step::Text(_) | Step::Comma | Step::Comment(_) => {
                    if width < BREAK {
                        column += space + width as usize;
                    } else {
                        let (first, last) = self.edges(step);

                        if column + space + first > limit {
                            return false;
                        }

                        column = last;
                    }

                    space = 0;

                    if column > limit {
                        return false;
                    }
                }

                Step::Space => space = 1,
                Step::Soft(is_spaced) => space |= usize::from(is_spaced),

                Step::Line(_) => {
                    column = margin;
                    space = 0;
                }

                Step::Group(Layout::Hug, _) | Step::Indent(..) | Step::Force => {
                    if let Step::Indent(Nesting::Always, end) = step {
                        column = margin;
                        space = 0;
                        position = end as usize;
                    }
                }

                Step::Group(layout, end) => {
                    let end = end as usize;

                    if self.fits(position..end, column + space, range.end) {
                        column += space + self.document.width(position..end) as usize;
                    } else if layout == Layout::Fit
                        || !self.reaches(Scan {
                            position,
                            column: column + space,
                            flat_until: 0,
                            end,
                        })
                    {
                        return false;
                    } else {
                        column = margin + 1;
                    }

                    space = 0;
                    position = end;
                }

                Step::Verbatim(_) | Step::Value(_) | Step::Targets(_) => return false,
            }
        }

        self.reaches(Scan {
            position: range.end,
            column,
            flat_until: 0,
            end: usize::MAX,
        })
    }

    fn reaches(&self, scan: Scan) -> bool {
        let Scan {
            mut position,
            mut column,
            flat_until,
            end,
        } = scan;

        let limit = self.options.width.get();
        let start = column;
        let mut depth = self.frames.len();
        let mut broken_until = 0;
        let mut space = 0;

        while position < end
            && let Some(step) = self.document.steps.get(position).copied()
        {
            while self.frames[depth - 1].end <= position {
                depth -= 1;
            }

            let width = self.document.width(position..position + 1);
            position += 1;

            match step {
                Step::Token(index)
                    if width > limit as u64
                        && end != usize::MAX
                        && matches!(
                            self.tree.token(index).kind,
                            TokenKind::QuotedString | TokenKind::RawString
                        ) =>
                {
                    return true;
                }

                Step::Text(_) if width > limit as u64 && end != usize::MAX => return true,

                Step::Token(_) | Step::Text(_) | Step::Comma | Step::Verbatim(_) => {
                    if width >= BREAK {
                        return column + space + self.edges(step).0 <= limit;
                    }

                    column += space + width as usize;
                    space = 0;

                    if column > limit {
                        return false;
                    }
                }

                Step::Comment(index) => {
                    let is_line = self.tree.comments[index as usize].kind == TokenKind::Comment;

                    if is_line || width >= BREAK {
                        return true;
                    }

                    column += space + width as usize;
                    space = 0;
                }

                Step::Space => space = 1,

                Step::Soft(is_spaced) => {
                    let is_flat = position > broken_until
                        && (position <= flat_until || self.frames[depth - 1].mode == Mode::Hug);

                    if !is_flat {
                        return column <= limit;
                    }

                    space |= usize::from(is_spaced);
                }

                Step::Group(layout, end) => {
                    let end = end as usize;
                    let width = self.document.width(position..end);

                    let broken = self.margin() + 1 + column + space - start;

                    if layout == Layout::Return && broken as u64 + width <= limit as u64 {
                        column += space + width as usize;
                        space = 0;
                        position = end;

                        if column > limit {
                            return false;
                        }
                    } else {
                        broken_until = broken_until.max(end);
                    }
                }

                Step::Line(_) | Step::Value(_) | Step::Targets(_) => return column <= limit,
                Step::Indent(..) | Step::Force => {}
            }
        }

        column <= limit
    }

    fn edges(&self, step: Step) -> (usize, usize) {
        let content = self.content(step);
        let first = content.split('\n').next().unwrap_or_default();
        let last = content.rsplit('\n').next().unwrap_or_default();

        (self.columns(first), self.columns(last))
    }

    fn columns(&self, text: &str) -> usize {
        columns(text, self.options.indent_width.get())
    }

    fn content(&self, step: Step) -> &'file str {
        let span = match step {
            Step::Token(index) => self.tree.token(index).span(),
            Step::Comment(index) => self.tree.comments[index as usize].span(),
            Step::Text(index) => return &self.document.texts[index as usize],
            Step::Verbatim(index) => return &self.text[self.regions[index as usize].clone()],
            Step::Comma => return ",",
            _ => return "",
        };

        &self.text[span.start..span.end]
    }

    fn flat(&mut self, range: Range<usize>) {
        for position in range {
            self.write(position);
        }
    }

    fn write(&mut self, position: usize) {
        let step = self.document.steps[position];

        match step {
            Step::Token(_) | Step::Text(_) | Step::Comma => {
                self.separate();
                let width = self.document.width(position..position + 1);

                if width < BREAK {
                    self.output.push_str(self.content(step));
                    self.column += width as usize;
                } else {
                    self.append(self.content(step));
                }
            }

            Step::Comment(index) => self.comment(index),
            Step::Verbatim(_) => self.verbatim(self.content(step)),
            Step::Space | Step::Soft(true) => self.widen(Gap::Space),
            Step::Line(false) => self.widen(Gap::Line),
            Step::Line(true) => self.widen(Gap::Blank),

            Step::Soft(false)
            | Step::Force
            | Step::Group(..)
            | Step::Indent(..)
            | Step::Value(_)
            | Step::Targets(_) => {}
        }
    }

    fn widen(&mut self, gap: Gap) {
        self.gap = self.gap.max(gap);
    }

    fn append(&mut self, text: &str) {
        self.output.push_str(text);

        self.column = match text.rsplit_once('\n') {
            Some((_, last)) => self.columns(last),
            None => self.column + self.columns(text),
        };
    }

    fn comment(&mut self, index: u32) {
        let comment = self.tree.comments[index as usize];
        let text = self.content(Step::Comment(index));
        let is_fresh = self.is_fresh();
        self.separate();

        if comment.kind == TokenKind::Comment {
            self.append(text.trim_end());
        } else if is_fresh
            && let Some((body, last)) = text.rsplit_once('\n')
            && last
                .trim_start()
                .bytes()
                .all(|byte| matches!(byte, b']' | b'='))
        {
            self.append(body);
            self.output.push('\n');
            self.column = 0;
            self.indent();
            self.append(last.trim_start());
        } else {
            self.append(text);
        }
    }

    fn verbatim(&mut self, text: &str) {
        let before = &self.text[..text.as_ptr().addr() - self.text.as_ptr().addr()];
        let line = before.rfind('\n').map_or(0, |end| end + 1);

        if self.is_fresh() && before[line..].trim_start().is_empty() {
            self.end_line();
            self.output.push_str(&before[line..]);
        } else {
            self.separate();
        }

        self.append(text);
    }

    fn end_line(&mut self) {
        if self.output.len() > self.start {
            let ending = match self.options.line_ending {
                LineEnding::LineFeed => "\n",
                LineEnding::CarriageReturnLineFeed => "\r\n",
            };

            self.output.push_str(ending);

            if self.gap == Gap::Blank {
                self.output.push_str(ending);
            }
        }

        self.column = 0;
        self.gap = Gap::None;
    }

    fn indent(&mut self) {
        let levels = self.frame().indentation;

        let (character, count) = match self.options.indentation {
            Indentation::Tabs => ('\t', levels),
            Indentation::Spaces => (' ', self.margin()),
        };

        self.output.extend(iter::repeat_n(character, count));
        self.column = self.margin();
    }

    fn separate(&mut self) {
        if self.is_fresh() {
            self.end_line();
            self.indent();
        } else if self.gap == Gap::Space {
            self.output.push(' ');
            self.column += 1;
        }

        self.gap = Gap::None;
    }
}
