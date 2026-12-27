use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ops::Range,
};

use instar_syntax::{
    Access, BindingIndex, File, GlobalIndex, Mode, Names, Target, is_require, unwrap,
};

use vermis::{
    token::{Symbol, TokenKind},
    tree::{ListEntry, NodeIndex, NodeKind, NodeList, TokenIndex, Tree},
};

use super::{Finding, Options, Rule, Symbols};

#[derive(Clone, Copy, Default)]
pub(crate) struct Usage(u8);

impl Usage {
    fn insert(&mut self, access: Access) {
        self.0 |= 1 << access as u8;
    }

    fn contains(self, access: Access) -> bool {
        self.0 & (1 << access as u8) != 0
    }

    pub(crate) fn is_read(self) -> bool {
        self.contains(Access::Read)
    }

    pub(crate) fn is_written(self) -> bool {
        self.contains(Access::Write)
    }

    pub(crate) fn is_used(self) -> bool {
        self.is_read() || self.contains(Access::Update) || self.contains(Access::Inspect)
    }
}

pub(crate) struct Context<'file> {
    pub(crate) file: &'file File,
    pub(crate) tree: &'file Tree<'file>,
    pub(crate) names: &'file Names,
    pub(crate) options: &'file Options,
    pub(crate) symbols: &'file Symbols,
    pub(crate) mode: Mode,
    pub(crate) findings: Vec<Finding>,
    usage: Vec<Usage>,

    replaced: Vec<bool>,

    mutated: HashSet<BindingIndex>,

    definitions: HashMap<GlobalIndex, NodeIndex>,

    declared: HashMap<GlobalIndex, NodeIndex>,
}

impl<'file> Context<'file> {
    pub(crate) fn new(file: &'file File, options: &'file Options, symbols: &'file Symbols) -> Self {
        let names = file.names();

        let usage = names
            .bindings()
            .map(|(index, _)| {
                let mut usage = Usage::default();

                for used in names.uses(Target::Binding(index)) {
                    usage.insert(used.access);
                }

                usage
            })
            .collect();

        Self {
            file,
            tree: file.tree(),
            names,
            options,
            symbols,
            mode: file.mode().unwrap_or(options.mode),
            findings: Vec::new(),
            usage,
            replaced: replaced(file),
            mutated: HashSet::new(),
            definitions: HashMap::new(),
            declared: HashMap::new(),
        }
    }

    pub(crate) fn is_enabled(&self, rule: Rule) -> bool {
        self.options.severity(rule).is_some()
    }

    pub(crate) fn report(
        &mut self,
        rule: Rule,
        node: NodeIndex,
        message: impl Into<Cow<'static, str>>,
    ) {
        self.report_range(rule, node, self.file.node(node), message);
    }

    pub(crate) fn report_range(
        &mut self,
        rule: Rule,
        node: NodeIndex,
        range: Range<usize>,
        message: impl Into<Cow<'static, str>>,
    ) {
        if self.is_enabled(rule) {
            self.findings.push(Finding {
                rule,
                range,
                message: message.into(),
                node,
            });
        }
    }

    pub(crate) fn kind(&self, node: NodeIndex) -> NodeKind {
        self.tree.node(node).kind()
    }

    pub(crate) fn text(&self, node: NodeIndex) -> &'file [u8] {
        self.tree.text(node)
    }

    pub(crate) fn name(&self, node: NodeIndex) -> Cow<'file, str> {
        String::from_utf8_lossy(self.text(node))
    }

    pub(crate) fn list(&self, list: NodeList) -> &'file [ListEntry] {
        self.tree.list(list)
    }

    pub(crate) fn token(&self, token: TokenIndex) -> TokenKind {
        self.tree.token(token).kind
    }

    pub(crate) fn arguments(&self, node: NodeIndex) -> &'file [ListEntry] {
        match self.kind(node) {
            NodeKind::Arguments { values, .. } => self.list(values),
            _ => &[],
        }
    }

    pub(crate) fn statements(&self, node: NodeIndex) -> &'file [ListEntry] {
        match self.kind(node) {
            NodeKind::Block { statements } => self.list(statements),
            _ => &[],
        }
    }

    pub(crate) fn binding(&self, node: NodeIndex) -> Option<BindingIndex> {
        match self.names.target(node)? {
            Target::Binding(index) => Some(index),
            Target::Global(_) => None,
        }
    }

    pub(crate) fn usage(&self, index: BindingIndex) -> Usage {
        self.usage[index.get()]
    }

    pub(crate) fn global(&self, node: NodeIndex) -> Option<&'file [u8]> {
        let node = unwrap(self.tree, node);

        match self.names.target(node)? {
            Target::Global(index) if !self.replaced[index.get()] => Some(self.text(node)),
            _ => None,
        }
    }

    pub(crate) fn is_import(&self, value: NodeIndex) -> bool {
        is_import(self.file, &self.replaced, value)
    }

    pub(crate) fn member(&self, node: NodeIndex) -> Option<(&'file [u8], &'file [u8])> {
        match self.kind(unwrap(self.tree, node)) {
            NodeKind::Field { receiver, name, .. } => {
                Some((self.global(receiver)?, self.text(name)))
            }

            _ => None,
        }
    }

    pub(crate) fn value(&self, node: NodeIndex) -> NodeIndex {
        let mut node = unwrap(self.tree, node);

        while let Some(index) = self.binding(node)
            && !self.names.is_changed(Target::Binding(index))
            && let Some(value) = self.names.binding(index).value
        {
            node = unwrap(self.tree, value);
        }

        node
    }

    pub(crate) fn mark_mutated(&mut self, node: NodeIndex) {
        if !self.options.mutated_tables_stay_local {
            return;
        }

        let mut node = unwrap(self.tree, node);

        loop {
            node = match self.kind(node) {
                NodeKind::Field { receiver, .. } | NodeKind::Index { receiver, .. } => {
                    unwrap(self.tree, receiver)
                }

                _ => match self.binding(node) {
                    Some(index) if self.mutated.insert(index) => {
                        let Some(value) = self.names.binding(index).value else {
                            return;
                        };

                        unwrap(self.tree, value)
                    }

                    _ => return,
                },
            };
        }
    }

    pub(crate) fn mutate(&mut self, target: NodeIndex) {
        if let NodeKind::Field { receiver, .. } | NodeKind::Index { receiver, .. } =
            self.kind(target)
        {
            self.mark_mutated(receiver);
        }
    }

    pub(crate) fn is_mutated(&self, index: BindingIndex) -> bool {
        self.mutated.contains(&index)
    }

    pub(crate) fn define(&mut self, node: NodeIndex) {
        let (name, is_function) = match self.kind(node) {
            NodeKind::Function {
                name: Some(name), ..
            } => match self.kind(name) {
                NodeKind::FunctionName { path, method, .. } => {
                    let path = self.list(path);

                    if path.len() > 1 || method.is_some() {
                        return self.mark_mutated(path[0].node);
                    }

                    (path[0].node, true)
                }

                _ => (name, false),
            },

            NodeKind::Class { name, .. } => (name, false),

            NodeKind::Declaration { declaration, .. } => match self.kind(declaration) {
                NodeKind::Binding { name, .. } => (name, false),
                _ => return,
            },

            _ => return,
        };

        if let Some(Target::Global(index)) = self.names.target(name) {
            if is_function {
                self.definitions.entry(index).or_insert(node);
            } else {
                self.declared.entry(index).or_insert(name);
            }
        }
    }

    pub(crate) fn definition(&self, index: GlobalIndex) -> Option<NodeIndex> {
        self.definitions.get(&index).copied()
    }

    pub(crate) fn is_declared(&self, index: GlobalIndex) -> bool {
        self.declared.contains_key(&index)
    }

    pub(crate) fn is_declaration(&self, name: NodeIndex) -> bool {
        matches!(self.names.target(name), Some(Target::Global(index))
            if self.declared.get(&index) == Some(&name))
    }

    pub(crate) fn report_header(
        &mut self,
        rule: Rule,
        node: NodeIndex,
        body: NodeIndex,
        message: impl Into<Cow<'static, str>>,
    ) {
        let last = self.tree.node(body).tokens().start.get() - 1;
        let end = self.file.range(self.tree.tokens[last].span()).end;

        self.report_range(rule, node, self.file.node(node).start..end, message);
    }

    pub(crate) fn statement(&self, node: NodeIndex) -> Range<usize> {
        let range = self.file.node(node);
        let first = self.tree.node(node).tokens().start.get();

        let export = first
            .checked_sub(1)
            .map(|position| &self.tree.tokens[position])
            .filter(|token| token.bytes(self.tree.source) == b"export");

        export.map_or(range.start, |token| self.file.range(token.span()).start)..range.end
    }

    pub(crate) fn is_ambient(&self, name: NodeIndex) -> bool {
        let first = self.tree.node(name).tokens().start.get();

        first.checked_sub(2).is_some_and(|position| {
            self.tree.tokens[position].bytes(self.tree.source) == b"declare"
        })
    }

    pub(crate) fn preceding(&self, node: NodeIndex) -> Option<TokenKind> {
        let first = self.tree.node(node).tokens().start.get();

        Some(self.tree.tokens[first.checked_sub(1)?].kind)
    }

    pub(crate) fn is_same_name(&self, left: NodeIndex, right: NodeIndex) -> bool {
        let target = self.names.target(unwrap(self.tree, left));

        target.is_some() && target == self.names.target(unwrap(self.tree, right))
    }

    pub(crate) fn is_similar(&self, left: NodeIndex, right: NodeIndex) -> bool {
        let tokens = |node: NodeIndex| {
            let range = self.tree.node(node).tokens();

            self.tree.tokens[range.start.get()..range.end.get()]
                .iter()
                .filter(|token| {
                    !matches!(
                        token.kind,
                        TokenKind::Symbol(Symbol::Comma | Symbol::Semicolon)
                    )
                })
                .map(|token| token.bytes(self.tree.source))
        };

        tokens(left).eq(tokens(right))
    }

    pub(crate) fn assignment(&self, node: NodeIndex) -> Option<(NodeIndex, NodeIndex)> {
        let NodeKind::Assignment {
            targets, values, ..
        } = self.kind(node)
        else {
            return None;
        };

        match (self.list(targets), self.list(values)) {
            ([target], [value]) => Some((target.node, value.node)),
            _ => None,
        }
    }
}

pub(crate) fn is_import(file: &File, replaced: &[bool], value: NodeIndex) -> bool {
    let NodeKind::Call { callee, .. } = file.tree().node(value).kind() else {
        return false;
    };

    is_require(file, value)
        && matches!(file.names().target(callee), Some(Target::Global(index))
            if !replaced[index.get()])
}

pub(crate) fn replaced(file: &File) -> Vec<bool> {
    let tree = file.tree();
    let names = file.names();

    let mut replaced: Vec<_> = names
        .globals()
        .map(|(index, _)| names.is_changed(Target::Global(index)))
        .collect();

    let environment = names
        .globals()
        .find(|(_, global)| tree.text(global.name) == b"_G");

    let Some((environment, _)) = environment else {
        return replaced;
    };

    if replaced[environment.get()] {
        return vec![true; replaced.len()];
    }

    for used in names.uses(Target::Global(environment)) {
        let next = tree.node(used.node).tokens().end.get();

        if let [dot, name, assignment] = tree.tokens[next..tree.tokens.len().min(next + 3)]
            && dot.kind == TokenKind::Symbol(Symbol::Dot)
            && assignment.kind == TokenKind::Symbol(Symbol::Assignment)
        {
            for (index, global) in names.globals() {
                replaced[index.get()] |= tree.text(global.name) == name.bytes(tree.source);
            }
        }
    }

    replaced
}
