use std::{ops::Range, sync::Arc};

use super::Color;

/// Document outline and references. All ranges are UTF-8 byte offsets into the original text.
#[derive(Clone, Debug)]
pub struct Analysis {
    /// Source declarations, calls and class relationships.
    pub outline: Outline,

    /// Nonoverlapping highlight spans in source order.
    pub tokens: Vec<Token>,

    /// Collapsible syntax and comment regions.
    pub folds: Vec<Fold>,

    /// `require` arguments awaiting workspace resolution.
    pub imports: Vec<Import>,

    /// Clickable HTTP and HTTPS addresses.
    pub links: Vec<Link>,

    /// Statically evaluable Roblox colors.
    pub colors: Vec<Color>,

    /// Local declarations and their uses.
    pub bindings: Vec<Binding>,

    pub(super) source: Arc<str>,
    pub(super) selections: Vec<Range<usize>>,
    pub(super) resolution: Resolution,
}

impl Analysis {
    /// Resolve a lexical occurrence only when the source is complete.
    #[must_use]
    pub fn binding(&self, offset: usize) -> Option<(&Binding, &Occurrence)> {
        let (index, occurrence) = self.occurrence(offset)?;

        Some((&self.bindings[index], occurrence))
    }

    pub(super) fn occurrence(&self, offset: usize) -> Option<(usize, &Occurrence)> {
        if !self.resolution.is_complete || !self.source.is_char_boundary(offset) {
            return None;
        }

        self.bindings
            .iter()
            .enumerate()
            .find_map(|(index, binding)| {
                binding
                    .occurrences
                    .iter()
                    .find(|occurrence| occurrence.range.contains(&offset))
                    .map(|occurrence| (index, occurrence))
            })
    }
}

/// Syntax for navigation and declaration documentation.
#[derive(Clone, Debug)]
pub struct Outline {
    /// Top-level declarations with nested children.
    pub symbols: Vec<Symbol>,

    /// Name ranges of called functions and methods.
    pub calls: Vec<Range<usize>>,

    /// Class names paired with their superclass names.
    pub superclasses: Vec<(Range<usize>, Range<usize>)>,

    pub(super) source: Arc<str>,
    pub(super) comments: Vec<Range<usize>>,
}

/// Outline entry with separate reveal and selection ranges.
#[derive(Clone, Debug)]
pub struct Symbol {
    /// Name as written in source.
    pub name: String,

    /// Declaration category for the outline.
    pub kind: SymbolKind,

    /// Entire declaration, including its body.
    pub range: Range<usize>,

    /// Name span to select on navigation.
    pub selection: Range<usize>,

    /// Declarations nested inside this one.
    pub children: Vec<Self>,
}

/// Declaration roles in the outline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SymbolKind {
    /// Function without a method receiver.
    Function,

    /// Receiver-qualified function, such as `Player:move`.
    Method,

    /// Reassignable value binding.
    Variable,

    /// Fixed binding, possibly to a mutable value.
    Constant,

    /// Name introduced by a type alias.
    Type,

    /// Class with nested member symbols.
    Class,

    /// Named table or class member.
    Property,
}

/// Highlight span with binding access information.
#[derive(Clone, Debug)]
pub struct Token {
    /// Bytes to highlight.
    pub range: Range<usize>,

    /// Syntactic role used for coloring.
    pub kind: TokenKind,

    /// Introduces a binding.
    pub is_declaration: bool,

    /// Binding forbids reassignment.
    pub is_read_only: bool,

    /// Reads and writes at this occurrence.
    pub access: Access,
}

/// Binding operations at one occurrence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Access {
    /// No associated binding.
    None,

    /// Uses the current value.
    Read,

    /// Declares or assigns a value.
    Write,

    /// Updates a value, as in `x += 1`.
    ReadWrite,
}

impl Access {
    /// Includes compound assignments.
    #[must_use]
    pub fn is_read(self) -> bool {
        matches!(self, Self::Read | Self::ReadWrite)
    }

    /// Includes declarations and compound assignments.
    #[must_use]
    pub fn is_write(self) -> bool {
        matches!(self, Self::Write | Self::ReadWrite)
    }

    pub(super) fn new(is_read: bool, is_write: bool) -> Self {
        match (is_read, is_write) {
            (false, false) => Self::None,
            (true, false) => Self::Read,
            (false, true) => Self::Write,
            (true, true) => Self::ReadWrite,
        }
    }
}

/// Highlighting roles before editor-specific mapping.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TokenKind {
    /// Qualifies a module member.
    Namespace,

    /// Type reference or alias.
    Type,

    /// Generic name such as `T` in `Box<T>`.
    TypeParameter,

    /// Name bound by a parameter list.
    Parameter,

    /// Local or global value.
    Variable,

    /// Table or class field.
    Property,

    /// Callable without a receiver.
    Function,

    /// Callable with a receiver.
    Method,

    /// Reserved or contextual keyword.
    Keyword,

    /// Includes compiler directives.
    Comment,

    /// Literal or text between interpolations.
    String,

    /// Numeric literal including any base prefix.
    Number,

    /// Operator or punctuation.
    Operator,

    /// Function attribute such as `@native`.
    Decorator,
}

/// Collapsible region in source bytes.
#[derive(Clone, Debug)]
pub struct Fold {
    /// Span before conversion to line numbers.
    pub range: Range<usize>,

    /// Category for selective folding.
    pub kind: FoldKind,
}

/// Regions an editor can collapse independently.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FoldKind {
    /// Multiline syntax such as a block.
    Region,

    /// Collapsible comment text.
    Comment,

    /// Consecutive import declarations.
    Imports,
}

/// `require` argument eligible for static resolution.
#[derive(Clone, Debug)]
pub struct Import {
    /// Full expression including string delimiters.
    pub range: Range<usize>,

    /// Decoded path or original instance expression.
    pub expression: ImportExpression,
}

/// How to resolve a `require` argument.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ImportExpression {
    /// String path with escapes decoded.
    Path(String),

    /// Instance path rooted at `script` or `game`.
    Instance(String),
}

/// Clickable URL in source text.
#[derive(Clone, Debug)]
pub struct Link {
    /// Bytes to make clickable.
    pub range: Range<usize>,

    /// Validated absolute HTTP or HTTPS URL.
    pub target: String,
}

/// Local declaration and its uses, excluding shadowed names.
#[derive(Clone, Debug)]
pub struct Binding {
    /// Name introduced by the declaration.
    pub name: String,

    /// Declaring construct and namespace.
    pub kind: BindingKind,

    /// Definition span for navigation.
    pub declaration: Range<usize>,

    /// Declaration and uses in source order.
    pub occurrences: Vec<Occurrence>,

    /// True for explicit names eligible for rename.
    pub can_rename: bool,

    /// Exported type alias or type function.
    pub is_exported: bool,
}

/// How a name enters scope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindingKind {
    /// Ordinary local value.
    Local,

    /// Function argument binding.
    Parameter,

    /// `for` loop variable.
    Loop,

    /// Local type alias.
    TypeAlias,

    /// Generic type or pack parameter.
    TypeParameter,
}

/// One declaration or use of a binding.
#[derive(Clone, Debug)]
pub struct Occurrence {
    /// Identifier bytes only.
    pub range: Range<usize>,

    /// Reads and writes at this site.
    pub access: Access,
}

/// Replacement relative to the original document.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Edit {
    /// Empty ranges insert at the given offset.
    pub range: Range<usize>,

    /// Empty text deletes the range.
    pub replacement: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Identity {
    Value(usize),
    Type(usize),
    Global(String),
    External(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Resolution {
    pub(super) identities: Vec<Identity>,
    pub(super) scopes: Vec<usize>,
    pub(super) is_complete: bool,
}
