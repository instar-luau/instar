/// One instance in a hierarchy ordered with parents before their children.
#[derive(Clone, Debug)]
pub struct Instance {
    /// Child name used in instance paths.
    pub name: String,

    /// Roblox type for member access.
    pub class: String,

    /// Parent index, absent only for the hierarchy root.
    pub parent: Option<usize>,

    /// Canonical source identity, present when the instance has one unambiguous source.
    pub module: Option<String>,
}

/// Starting points for resolving `game` and `script`.
#[derive(Clone, Debug)]
pub struct Location {
    /// Host key for the tree rooted at `game`.
    pub hierarchy: String,

    /// Script index, absent for sources outside the hierarchy.
    pub script: Option<usize>,
}
