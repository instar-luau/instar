use std::ops::Range;

use vermis::tree::{NodeIndex, Tree};

use super::{BindingIndex, GlobalIndex, ScopeIndex, collector::Collector};

/// Whether a name stands for a value or a type.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Space {
    /// Exists at runtime.
    Value,

    /// Exists while checking types.
    Type,
}

/// Syntax that declares a name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindingKind {
    /// `local` or `const` variable.
    Variable,

    /// `local`, `const`, or exported function.
    Function,

    /// `local`, `const`, or exported class.
    Class,

    /// Function parameter.
    Parameter,

    /// Variable of a `for` loop.
    Loop,

    /// `self` in a function declared with a colon.
    Receiver,

    /// Type alias.
    Alias,

    /// Type function.
    TypeFunction,

    /// Extern type.
    Extern,

    /// Generic type.
    Generic,

    /// Generic type pack.
    Pack,
}

impl BindingKind {
    /// Returns whether the declared name is a value or a type.
    #[must_use]
    pub fn space(self) -> Space {
        match self {
            Self::Variable
            | Self::Function
            | Self::Class
            | Self::Parameter
            | Self::Loop
            | Self::Receiver => Space::Value,

            Self::Alias | Self::TypeFunction | Self::Extern | Self::Generic | Self::Pack => {
                Space::Type
            }
        }
    }
}

/// Declared name.
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    /// Name node, which a receiver does not have.
    pub name: Option<NodeIndex>,

    /// Statement, function, or generic that declares the name.
    pub declaration: NodeIndex,

    /// Declaring syntax.
    pub kind: BindingKind,

    /// Scope that the name belongs to.
    pub scope: ScopeIndex,

    /// Expression at the same position in the declaration.
    pub value: Option<NodeIndex>,

    /// Binding of the same name that this one hides.
    pub shadows: Option<BindingIndex>,

    /// Whether assignments are errors.
    pub is_constant: bool,

    /// Whether other modules can see the name.
    pub is_exported: bool,
}

/// Name that a file uses without declaring it.
#[derive(Clone, Copy, Debug)]
pub struct Global {
    /// First name node.
    pub name: NodeIndex,

    /// Whether the name is a value or a type.
    pub space: Space,
}

/// Part of a file whose declarations are not visible outside it.
#[derive(Clone, Copy, Debug)]
pub struct Scope {
    /// Enclosing scope.
    pub parent: Option<ScopeIndex>,

    /// Node that the scope belongs to.
    pub node: NodeIndex,

    /// Innermost function, or the root.
    pub function: NodeIndex,

    /// Whether the code runs while checking types.
    pub is_type_function: bool,
}

/// What a name refers to.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Target {
    /// Name declared in the file.
    Binding(BindingIndex),

    /// Name declared elsewhere.
    Global(GlobalIndex),
}

/// What code does with a name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Access {
    /// Uses the value.
    Read,

    /// Replaces the value.
    Write,

    /// Replaces the value with one computed from it.
    Update,

    /// Uses only the type.
    Inspect,
}

impl Access {
    /// Returns whether the name has another value afterwards.
    #[must_use]
    pub fn is_change(self) -> bool {
        matches!(self, Self::Write | Self::Update)
    }
}

/// Name that refers to a declaration.
#[derive(Clone, Copy, Debug)]
pub struct Use {
    /// Name node.
    pub node: NodeIndex,

    /// What the name refers to.
    pub target: Target,

    /// What the code does with the name.
    pub access: Access,

    /// Scope that the name appears in.
    pub scope: ScopeIndex,
}

/// Every declaration in a file and the names that refer to it.
#[derive(Debug)]
pub struct Names {
    bindings: Vec<Binding>,
    globals: Vec<Global>,
    scopes: Vec<Scope>,

    uses: Vec<Use>,

    starts: Vec<u32>,

    targets: Vec<Option<Target>>,
}

impl Names {
    pub(crate) fn new(tree: &Tree<'_>) -> Self {
        Collector::new(tree).collect()
    }

    pub(crate) fn group(
        bindings: Vec<Binding>,
        globals: Vec<Global>,
        scopes: Vec<Scope>,
        order: &[Use],
        targets: Vec<Option<Target>>,
    ) -> Self {
        let mut starts = vec![0; bindings.len() + globals.len() + 1];

        for usage in order {
            starts[slot(bindings.len(), usage.target) + 1] += 1;
        }

        for index in 1..starts.len() {
            starts[index] += starts[index - 1];
        }

        let mut next = starts.clone();
        let mut uses = order.to_vec();

        for usage in order {
            let position = &mut next[slot(bindings.len(), usage.target)];
            uses[*position as usize] = *usage;
            *position += 1;
        }

        Self {
            bindings,
            globals,
            scopes,
            uses,
            starts,
            targets,
        }
    }

    /// Returns every declared name in the order it comes into scope.
    pub fn bindings(&self) -> impl ExactSizeIterator<Item = (BindingIndex, &Binding)> {
        self.bindings
            .iter()
            .enumerate()
            .map(|(index, binding)| (BindingIndex::new(index), binding))
    }

    /// Returns a declared name.
    #[must_use]
    pub fn binding(&self, index: BindingIndex) -> &Binding {
        &self.bindings[index.get()]
    }

    /// Returns every undeclared name in the order it is first used.
    pub fn globals(&self) -> impl ExactSizeIterator<Item = (GlobalIndex, &Global)> {
        self.globals
            .iter()
            .enumerate()
            .map(|(index, global)| (GlobalIndex::new(index), global))
    }

    /// Returns a scope.
    #[must_use]
    pub fn scope(&self, index: ScopeIndex) -> &Scope {
        &self.scopes[index.get()]
    }

    /// Returns the uses of a name in source order, without its declaration.
    #[must_use]
    pub fn uses(&self, target: Target) -> &[Use] {
        let slot = slot(self.bindings.len(), target);

        &self.uses[Range {
            start: self.starts[slot] as usize,
            end: self.starts[slot + 1] as usize,
        }]
    }

    /// Returns whether anything replaces the value of a name after its declaration.
    #[must_use]
    pub fn is_changed(&self, target: Target) -> bool {
        self.uses(target)
            .iter()
            .any(|usage| usage.access.is_change())
    }

    /// Returns what a name node declares or refers to.
    #[must_use]
    pub fn target(&self, node: NodeIndex) -> Option<Target> {
        self.targets[node.get()]
    }
}

fn slot(bindings: usize, target: Target) -> usize {
    match target {
        Target::Binding(index) => index.get(),
        Target::Global(index) => bindings + index.get(),
    }
}
