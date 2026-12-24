use std::ops::Range;

use vermis::{
    token::{Token, TokenKind},
    tree::{NodeIndex, NodeKind, TokenIndex, Tree},
};

use super::{BindingKind, File, Names, Target, unwrap};

/// What a piece of code stands for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HighlightKind {
    /// Module that qualifies a type.
    Namespace,

    /// Type that is declared elsewhere, or a class.
    Type,

    /// Generic type or type pack.
    TypeParameter,

    /// Function parameter.
    Parameter,

    /// Any other value.
    Variable,

    /// Field of a table or class.
    Property,

    /// Function that is declared or called.
    Function,

    /// Function that is declared or called with a colon.
    Method,

    /// Keyword, wherever it is one.
    Keyword,

    /// Comment, including directives.
    Comment,

    /// String, or the text between interpolated values.
    String,

    /// Number.
    Number,

    /// Operator or punctuation.
    Operator,

    /// Attribute such as `@native`.
    Attribute,
}

/// Piece of code to color.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Highlight {
    /// Byte range in the whole text.
    pub range: Range<usize>,

    /// What the range stands for.
    pub kind: HighlightKind,

    /// Whether the name is declared here.
    pub is_declaration: bool,

    /// Whether the name is declared with `const`.
    pub is_constant: bool,
}

/// Returns every token and comment of a file that has a color, in order.
#[must_use]
pub fn highlights(file: &File) -> Vec<Highlight> {
    let tree = file.tree();

    let highlight = |token: &Token| {
        Some(Highlight {
            range: file.range(token.span()),
            kind: lexical(token.kind)?,
            is_declaration: false,
            is_constant: false,
        })
    };

    let mut highlighter = Highlighter {
        tree,
        names: file.names(),
        tokens: tree.tokens.iter().map(highlight).collect(),
    };

    for node in tree.nodes() {
        highlighter.node(node);
    }

    let mut highlights: Vec<_> = highlighter
        .tokens
        .into_iter()
        .chain(tree.comments.iter().map(highlight))
        .flatten()
        .collect();

    highlights.sort_by_key(|highlight| highlight.range.start);

    highlights
}

fn lexical(kind: TokenKind) -> Option<HighlightKind> {
    Some(match kind {
        TokenKind::Comment | TokenKind::BlockComment | TokenKind::MalformedComment => {
            HighlightKind::Comment
        }

        TokenKind::RawString
        | TokenKind::QuotedString
        | TokenKind::MalformedString
        | TokenKind::InterpolatedStringStart
        | TokenKind::InterpolatedStringMiddle
        | TokenKind::InterpolatedStringEnd
        | TokenKind::InterpolatedStringSimple => HighlightKind::String,

        TokenKind::Name => HighlightKind::Variable,
        TokenKind::Number => HighlightKind::Number,
        TokenKind::Attribute => HighlightKind::Attribute,
        TokenKind::Keyword(_) => HighlightKind::Keyword,
        TokenKind::Symbol(_) => HighlightKind::Operator,

        TokenKind::EndOfFile
        | TokenKind::InvalidUnicode
        | TokenKind::InvalidInterpolationDoubleBrace
        | TokenKind::InvalidCharacter { .. } => return None,
    })
}

struct Highlighter<'file> {
    tree: &'file Tree<'file>,
    names: &'file Names,
    tokens: Vec<Option<Highlight>>,
}

impl Highlighter<'_> {
    fn token(&mut self, token: TokenIndex) -> Option<&mut Highlight> {
        self.tokens[token.get()].as_mut()
    }

    fn name(&mut self, name: NodeIndex) -> Option<&mut Highlight> {
        self.token(self.tree.node(name).tokens().start)
    }

    fn mark(&mut self, name: NodeIndex, kind: HighlightKind) {
        if let Some(highlight) = self.name(name) {
            highlight.kind = kind;
        }
    }

    fn declare(&mut self, name: NodeIndex, kind: HighlightKind) {
        if let Some(highlight) = self.name(name) {
            highlight.kind = kind;
            highlight.is_declaration = true;
        }
    }

    fn keywords(&mut self, tokens: impl IntoIterator<Item = Option<TokenIndex>>) {
        for token in tokens.into_iter().flatten() {
            if let Some(highlight) = self.token(token) {
                highlight.kind = HighlightKind::Keyword;
            }
        }
    }

    fn node(&mut self, node: NodeIndex) {
        match self.tree.node(node).kind() {
            NodeKind::Name { .. } => self.reference(node),

            NodeKind::Field { name, .. }
            | NodeKind::TableField {
                key: Some(name),
                opening: None,
                ..
            } => self.mark(name, HighlightKind::Property),

            NodeKind::MethodCall { method, .. } => self.mark(method, HighlightKind::Method),

            NodeKind::Call { callee, .. } => {
                let callee = unwrap(self.tree, callee);

                match self.tree.node(callee).kind() {
                    NodeKind::Name { .. } => self.mark(callee, HighlightKind::Function),
                    NodeKind::Field { name, .. } => self.mark(name, HighlightKind::Function),
                    _ => {}
                }
            }

            NodeKind::Function { prefix, name, .. } => {
                self.keywords([prefix]);

                if let Some(name) = name
                    && matches!(self.tree.node(name).kind(), NodeKind::Name { .. })
                {
                    self.declare(name, HighlightKind::Function);
                }
            }

            NodeKind::FunctionName { path, method, .. } => {
                for entry in self.tree.list(path).iter().skip(1) {
                    self.mark(entry.node, HighlightKind::Property);
                }

                if let Some(entry) = self.tree.list(path).last()
                    && method.is_none()
                {
                    self.declare(entry.node, HighlightKind::Function);
                }

                if let Some(method) = method {
                    self.declare(method, HighlightKind::Method);
                }
            }

            NodeKind::Class {
                prefix,
                open,
                keyword,
                name,
                with,
                ..
            } => {
                self.keywords([prefix, open, keyword, with]);
                self.declare(name, HighlightKind::Type);
            }

            NodeKind::Extends {
                keyword,
                superclass,
            } => {
                self.keywords([Some(keyword)]);
                self.mark(superclass, HighlightKind::Type);
            }

            NodeKind::Parameters { parameters, .. } => {
                for entry in self.tree.list(parameters) {
                    if let NodeKind::Binding { name, .. } = self.tree.node(entry.node).kind() {
                        self.declare(name, HighlightKind::Parameter);
                    }
                }
            }

            NodeKind::Property { public, binding } => {
                self.keywords([Some(public)]);

                if let NodeKind::Binding { name, .. } = self.tree.node(binding).kind() {
                    self.declare(name, HighlightKind::Property);
                }
            }

            NodeKind::TypeField { access, key, .. } => {
                self.keywords([access]);
                self.mark(key, HighlightKind::Property);
            }

            NodeKind::TypeName {
                namespace, name, ..
            } => {
                if let Some(namespace) = namespace {
                    self.mark(namespace, HighlightKind::Namespace);
                }

                if self.names.target(name).is_none() || !self.is_generic(name) {
                    self.mark(name, HighlightKind::Type);
                }
            }

            NodeKind::TypeParameter { name, .. } => self.declare(name, HighlightKind::Parameter),
            NodeKind::Attribute { name, .. } => self.mark(name, HighlightKind::Attribute),

            NodeKind::TypeTable { access, .. } | NodeKind::TypeIndexer { access, .. } => {
                self.keywords([access]);
            }

            NodeKind::Declaration {
                keyword, external, ..
            } => self.keywords([Some(keyword), external]),

            NodeKind::TypeAlias { keyword, .. }
            | NodeKind::Constant { keyword, .. }
            | NodeKind::Export { keyword, .. }
            | NodeKind::TypeOf { keyword, .. }
            | NodeKind::Continue { keyword } => self.keywords([Some(keyword)]),

            _ => {}
        }
    }

    fn is_generic(&self, name: NodeIndex) -> bool {
        matches!(self.names.target(name), Some(Target::Binding(index))
            if matches!(self.names.binding(index).kind, BindingKind::Generic | BindingKind::Pack))
    }

    fn reference(&mut self, name: NodeIndex) {
        let Some(Target::Binding(index)) = self.names.target(name) else {
            return;
        };

        let binding = *self.names.binding(index);

        let is_function = binding.value.is_some_and(|value| {
            matches!(
                self.tree.node(unwrap(self.tree, value)).kind(),
                NodeKind::Function { .. }
            )
        });

        let Some(highlight) = self.name(name) else {
            return;
        };

        highlight.is_declaration = binding.name == Some(name);
        highlight.is_constant = binding.is_constant;

        highlight.kind = match binding.kind {
            BindingKind::Function => HighlightKind::Function,
            BindingKind::Variable | BindingKind::Loop if is_function => HighlightKind::Function,
            BindingKind::Variable | BindingKind::Loop => HighlightKind::Variable,
            BindingKind::Parameter | BindingKind::Receiver => HighlightKind::Parameter,
            BindingKind::Generic | BindingKind::Pack => HighlightKind::TypeParameter,

            BindingKind::Class
            | BindingKind::Alias
            | BindingKind::TypeFunction
            | BindingKind::Extern => HighlightKind::Type,
        };
    }
}
