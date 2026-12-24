use vermis::{
    token::TokenKind,
    tree::{ListEntry, NodeIndex, NodeKind},
};

use super::{
    collections::Entries,
    cursor::{Builder, Gap, Place},
};

use crate::{
    document::{Layout, Nesting, Step, Targets},
    imports::Run,
};

impl Builder<'_> {
    pub(crate) fn root(&mut self, block: NodeIndex) {
        while let Some(comment) = self.next_comment()
            && comment.kind == TokenKind::Comment
            && self.text(comment).starts_with("--!")
        {
            self.push_comment();
            self.document.line(false);
        }

        if let NodeKind::Block { statements } = self.tree.node(block).kind() {
            self.sequence(self.tree.list(statements), Entries::Statements, Place::Open);
        }
    }

    pub(crate) fn statements(&mut self, entries: &[ListEntry]) {
        self.sequence(entries, Entries::Statements, Place::Open);
    }

    pub(crate) fn entries(&mut self, entries: &[ListEntry], kind: Entries) {
        self.sequence(entries, kind, Place::Open);
    }

    fn sequence(&mut self, entries: &[ListEntry], kind: Entries, mut place: Place) {
        let mut runs = if kind == Entries::Statements {
            self.runs(entries)
        } else {
            Vec::new()
        }
        .into_iter()
        .peekable();

        let mut previous: Option<NodeIndex> = None;
        let mut position = 0;

        while let Some(entry) = entries.get(position).copied() {
            if self.tree.node(entry.node).tokens().start.get() < self.token {
                self.finish(entry, kind);
                position += 1;

                continue;
            }

            if !self.is_at_region()
                && let Some(run) = runs.next_if(|run| run.range.start == position)
            {
                let end = run.range.end;
                previous = Some(self.run(entries, run, previous, place));
                place = Place::Between;
                position = end;

                continue;
            }

            if previous.is_some_and(|previous| self.imports.is_separate(previous, entry.node)) {
                self.document.line(true);
            }

            self.between(kind, place);
            place = Place::Between;

            if self.is_at_region() {
                self.verbatim();
                previous = None;

                continue;
            }

            self.node(entry.node);
            self.finish(entry, kind);
            previous = Some(entry.node);
            position += 1;
        }

        while self.is_at_region() {
            self.between(kind, place);
            self.verbatim();
            place = Place::Between;
        }

        let place = if place == Place::Open {
            Place::Whole
        } else {
            Place::Close
        };

        self.gap(match kind {
            Entries::Statements => Gap::Line(place),
            Entries::Fields => Gap::Soft(place, true),
        });
    }

    fn between(&mut self, kind: Entries, place: Place) {
        let is_line = kind == Entries::Statements || place == Place::Between && self.has_blank();

        self.gap(if is_line {
            Gap::Line(place)
        } else {
            Gap::Soft(place, true)
        });
    }

    fn finish(&mut self, entry: ListEntry, kind: Entries) {
        if entry
            .separator
            .is_none_or(|separator| separator.get() != self.token)
            || self.is_at_region()
        {
            return;
        }

        match kind {
            Entries::Statements => self.token(),

            Entries::Fields => {
                self.comma();
            }
        }
    }

    fn runs(&self, entries: &[ListEntry]) -> Vec<Run> {
        if self.imports.is_sorted() && !self.is_done {
            self.imports.runs(entries, self.regions)
        } else {
            Vec::new()
        }
    }

    fn run(
        &mut self,
        entries: &[ListEntry],
        run: Run,
        mut previous: Option<NodeIndex>,
        place: Place,
    ) -> NodeIndex {
        while self.comment < run.comments[0].start {
            self.document.space();
            self.push_comment();
        }

        if place == Place::Between && self.has_blank() {
            self.document.line(true);
        }

        for (slot, position) in run.order.into_iter().enumerate() {
            let entry = entries[position];
            let offset = position - run.range.start;

            if previous.is_some_and(|previous| self.imports.is_separate(previous, entry.node)) {
                self.document.line(true);
            }

            self.token = self.tree.node(entry.node).tokens().start.get();
            self.comment = run.comments[offset].start;

            self.gap(Gap::Line(if slot == 0 || offset == 0 {
                Place::Open
            } else {
                Place::Between
            }));

            self.node(entry.node);
            self.finish(entry, Entries::Statements);

            while self.comment < run.comments[offset].end {
                self.document.space();
                self.push_comment();
            }

            previous = Some(entry.node);
        }

        let last = entries[run.range.end - 1];

        self.token = last.separator.map_or_else(
            || self.tree.node(last.node).tokens().end.get(),
            |separator| separator.get() + 1,
        );

        self.comment = run.comments[run.range.len() - 1].end;

        previous.unwrap_or(last.node)
    }

    pub(crate) fn body(&mut self, block: NodeIndex) {
        self.indent(Nesting::Always, |builder| builder.node(block));
    }

    pub(crate) fn assignment(&mut self, targets: &[ListEntry], values: &[ListEntry]) {
        match targets {
            targets if values.is_empty() => self.hanging(targets),

            [target] => {
                self.node(target.node);
                self.space();
                self.token();
                self.values(values);
            }

            targets => {
                let index = self.document.targets.len();
                self.document.targets.push(Targets::default());
                self.document.push(Step::Targets(index as u32), 0);
                let mut continuation = None;

                for entry in targets {
                    if continuation.is_some() {
                        self.gap(Gap::Soft(Place::Between, true));
                    }

                    self.entry(*entry);
                    continuation.get_or_insert(self.document.len());
                }

                self.space();
                self.token();
                let start = self.document.len();
                self.values(values);

                self.document.targets[index] = Targets {
                    continuation: continuation.unwrap_or(start),
                    values: start,
                    end: self.document.len(),
                };
            }
        }
    }

    fn values(&mut self, values: &[ListEntry]) {
        if let [value] = values {
            self.value(|builder| builder.node(value.node));

            return;
        }

        self.group(Layout::Fit, |builder| {
            builder.indent(Nesting::Broken, |builder| {
                builder.gap(Gap::Soft(Place::Between, true));
                builder.list(values);
            });
        });
    }

    pub(crate) fn value(&mut self, content: impl FnOnce(&mut Self)) {
        let start = self.document.len();
        self.document.push(Step::Value(0), 0);
        let is_broken = self.space();
        content(self);
        let end = self.document.len() as u32;

        self.document.steps[start] = if is_broken {
            Step::Indent(Nesting::Always, end)
        } else {
            Step::Value(end)
        };
    }

    pub(crate) fn returned(&mut self, values: &[ListEntry]) {
        if values.is_empty() {
            return;
        }

        self.space();
        self.hanging(values);
    }

    pub(crate) fn branches(&mut self, branches: &[ListEntry], otherwise: Option<NodeIndex>) {
        for branch in branches {
            if let NodeKind::Branch {
                condition, body, ..
            } = self.tree.node(branch.node).kind()
            {
                self.framed(|builder| builder.condition(condition));
                self.body(body);
            }
        }

        if let Some(otherwise) = otherwise
            && let NodeKind::Else { body, .. } = self.tree.node(otherwise).kind()
        {
            self.token();
            self.body(body);
        }

        self.token();
    }

    pub(crate) fn repeat(&mut self, body: NodeIndex, condition: NodeIndex) {
        self.token();
        self.body(body);

        self.group(Layout::Fit, |builder| {
            builder.token();

            builder.indent(Nesting::Broken, |builder| {
                builder.gap(Gap::Soft(Place::Between, true));
                builder.condition(condition);
            });
        });
    }

    pub(crate) fn iteration(&mut self, kind: NodeKind) {
        let entry = |node, separator| ListEntry { node, separator };

        let body = match kind {
            NodeKind::GenericFor {
                bindings,
                values,
                body,
                ..
            } => {
                self.framed(|builder| {
                    builder.assignment(builder.tree.list(bindings), builder.tree.list(values));
                });

                body
            }

            NodeKind::NumericFor {
                binding,
                start,
                range_separator,
                end,
                step_separator,
                step,
                body,
                ..
            } => {
                let mut values = vec![entry(start, range_separator), entry(end, step_separator)];
                values.extend(step.map(|step| entry(step, None)));
                self.framed(|builder| builder.assignment(&[entry(binding, None)], &values));

                body
            }

            _ => return,
        };

        self.body(body);
        self.token();
    }

    pub(crate) fn function(&mut self, kind: NodeKind) {
        let NodeKind::Function {
            attributes,
            prefix,
            name,
            generics,
            parameters,
            returns,
            body,
            ..
        } = kind
        else {
            return;
        };

        if let Some(attributes) = attributes {
            self.attributes(attributes, name.is_none());
        }

        if prefix.is_some() {
            self.token();
            self.space();
        }

        self.token();

        if let Some(name) = name {
            self.space();
            self.node(name);
        }

        if let Some(generics) = generics {
            self.node(generics);
        }

        self.node(parameters);

        if let Some(returns) = returns {
            self.group(Layout::Return, |builder| builder.node(returns));
        }

        if let Some(body) = body {
            self.body(body);
            self.token();
        }
    }

    pub(crate) fn class(&mut self, kind: NodeKind, members: &[ListEntry]) {
        let NodeKind::Class {
            name,
            extends,
            with,
            ..
        } = kind
        else {
            return;
        };

        while self.token < self.tree.node(name).tokens().start.get() {
            self.token();
            self.space();
        }

        self.node(name);

        if let Some(extends) = extends {
            self.space();
            self.node(extends);
        }

        if with.is_some() {
            self.space();
            self.token();
        }

        self.indent(Nesting::Always, |builder| builder.statements(members));
        self.token();
    }

    pub(crate) fn attributes(&mut self, index: NodeIndex, is_inline: bool) {
        let NodeKind::Attributes { attributes } = self.tree.node(index).kind() else {
            return;
        };

        for attribute in self.tree.list(attributes) {
            self.node(attribute.node);

            self.gap(if is_inline {
                Gap::Space
            } else {
                Gap::Line(Place::Whole)
            });
        }
    }
}
