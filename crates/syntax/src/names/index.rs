macro_rules! index {
    ($(#[$description:meta])* $index:ident) => {
        $(#[$description])*
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $index(u32);

        impl $index {
            pub(crate) fn new(index: usize) -> Self {
                Self(index as u32)
            }

            /// Returns the zero-based position.
            #[must_use]
            pub fn get(self) -> usize {
                self.0 as usize
            }
        }
    };
}

index!(
    /// Identifies a declared name.
    BindingIndex
);

index!(
    /// Identifies a name that a file uses without declaring it.
    GlobalIndex
);

index!(
    /// Identifies a scope.
    ScopeIndex
);
