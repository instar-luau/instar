use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    iter,
    path::{Path, PathBuf},
    ptr,
    sync::Arc,
};

use super::{
    node::{Context, Node},
    rules::is_data,
};

use crate::paths::is_source;

/// Part of a Roblox place or model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Instance {
    /// Name among its siblings, which may repeat.
    pub name: String,

    /// Class such as `ModuleScript`.
    pub class: String,

    /// Containing instance, which comes earlier in the tree.
    pub parent: Option<usize>,

    /// Contained instances.
    pub children: Vec<usize>,

    /// File with the instance's code.
    pub source: Option<PathBuf>,

    pub(crate) context: Option<Context>,
}

/// Instances of one Rojo project or sourcemap. The first one contains all others.
#[derive(Debug, Eq, PartialEq)]
pub struct Tree {
    path: PathBuf,
    instances: Vec<Instance>,
    scripts: HashMap<PathBuf, Vec<usize>>,
}

/// Instance that a file provides the code of.
#[derive(Clone, Debug)]
pub struct Location {
    /// Tree with the instance.
    pub tree: Arc<Tree>,

    /// Position of the instance in the tree.
    pub instance: usize,
}

impl Location {
    /// Returns the instance itself.
    #[must_use]
    pub fn get(&self) -> &Instance {
        &self.tree.instances[self.instance]
    }

    pub(crate) fn with(&self, instance: usize) -> Self {
        Self {
            tree: Arc::clone(&self.tree),
            instance,
        }
    }
}

impl Eq for Location {}

impl Hash for Location {
    fn hash<State: Hasher>(&self, state: &mut State) {
        ptr::hash(&raw const *self.tree, state);
        self.instance.hash(state);
    }
}

impl PartialEq for Location {
    fn eq(&self, other: &Self) -> bool {
        self.instance == other.instance && ptr::eq(&raw const *self.tree, &raw const *other.tree)
    }
}

impl Tree {
    pub(crate) fn new<Failure>(
        path: &Path,
        root: Option<&Node>,
        resolve: &dyn Fn(&Path) -> Result<PathBuf, Failure>,
    ) -> Result<Self, Failure> {
        let mut tree = Self {
            path: path.to_owned(),
            instances: Vec::new(),
            scripts: HashMap::new(),
        };

        if let Some(root) = root {
            tree.insert(root, None, resolve)?;
        }

        Ok(tree)
    }

    fn insert<Failure>(
        &mut self,
        node: &Node,
        parent: Option<usize>,
        resolve: &dyn Fn(&Path) -> Result<PathBuf, Failure>,
    ) -> Result<usize, Failure> {
        let index = self.instances.len();
        let mut sources = Vec::new();

        for path in &node.file_paths {
            if is_source(path) || is_data(path) {
                let path = resolve(path)?;

                if !sources.contains(&path) {
                    sources.push(path);
                }
            }
        }

        for source in &sources {
            self.scripts.entry(source.clone()).or_default().push(index);
        }

        self.instances.push(Instance {
            name: node.name.clone(),
            class: node.class.clone(),
            parent,
            children: Vec::with_capacity(node.children.len()),
            context: node.context,
            source: if sources.len() == 1 {
                sources.pop()
            } else {
                None
            },
        });

        for child in &node.children {
            let child = self.insert(child, Some(index), resolve)?;
            self.instances[index].children.push(child);
        }

        Ok(index)
    }

    /// Returns the project or sourcemap that describes the tree.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns every instance, containing ones first.
    #[must_use]
    pub fn instances(&self) -> &[Instance] {
        &self.instances
    }

    /// Returns the instances that a file provides the code of.
    #[must_use]
    pub fn scripts(&self, path: &Path) -> &[usize] {
        self.scripts.get(path).map_or(&[], Vec::as_slice)
    }

    /// Returns the `DataModel` that scripts know as `game`.
    #[must_use]
    pub fn game(&self) -> Option<usize> {
        (self.instances.first()?.class == "DataModel").then_some(0)
    }

    /// Returns the instance that scripts know as `workspace`.
    #[must_use]
    pub fn workspace(&self) -> Option<usize> {
        match self.instances.first()?.class.as_str() {
            "Workspace" => Some(0),
            "DataModel" => self.service("Workspace"),
            _ => None,
        }
    }

    /// Returns the only instance of a class directly inside `game`.
    #[must_use]
    pub fn service(&self, class: &str) -> Option<usize> {
        self.only(self.game()?, |instance| instance.class == class)
    }

    /// Returns the only child with a name.
    #[must_use]
    pub fn child(&self, instance: usize, name: &str) -> Option<usize> {
        self.only(instance, |child| child.name == name)
    }

    /// Returns the only descendant with a name at the smallest depth that has one.
    #[must_use]
    pub fn descendant(&self, instance: usize, name: &str) -> Option<usize> {
        let mut found = Vec::new();
        self.descendants(instance, name, &mut found);

        match found.as_slice() {
            [instance] => Some(*instance),
            _ => None,
        }
    }

    fn descendants(&self, instance: usize, name: &str, found: &mut Vec<usize>) {
        let count = found.len();
        let children = &self.instances[instance].children;

        found.extend(
            children
                .iter()
                .filter(|child| self.instances[**child].name == name),
        );

        if found.len() == count {
            for child in children {
                self.descendants(*child, name, found);
            }
        }
    }

    /// Returns the containing instances, innermost first.
    pub fn ancestors(&self, instance: usize) -> impl Iterator<Item = usize> {
        iter::successors(self.instances[instance].parent, |ancestor| {
            self.instances[*ancestor].parent
        })
    }

    fn only(&self, instance: usize, is_match: impl Fn(&Instance) -> bool) -> Option<usize> {
        let mut matches = self.instances[instance]
            .children
            .iter()
            .filter(|child| is_match(&self.instances[**child]));

        let found = matches.next()?;

        matches.next().is_none().then_some(*found)
    }
}
