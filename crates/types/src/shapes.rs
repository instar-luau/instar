use std::{collections::HashMap, path::Path};

use instar_project::{Location, Tree, Usage};

#[derive(Eq, Hash, PartialEq)]
enum Shape<'graph> {
    Class(&'graph str),

    Whole {
        name: &'graph str,
        class: &'graph str,
        source: Option<&'graph Path>,
        children: Vec<usize>,
    },
}

#[derive(Default)]
pub(crate) struct Shapes<'graph> {
    numbers: HashMap<Shape<'graph>, usize>,
    trees: HashMap<&'graph Path, Vec<usize>>,
}

impl<'graph> Shapes<'graph> {
    pub(crate) fn number(&mut self, script: &'graph Location, usage: Usage) -> usize {
        let tree: &'graph Tree = &script.tree;
        let instance = &tree.instances()[usage.instance];

        if !usage.is_whole || instance.parent.is_none() {
            return self.intern(Shape::Class(&instance.class));
        }

        if !self.trees.contains_key(tree.path()) {
            let mut numbers = vec![0; tree.instances().len()];

            for (index, instance) in tree.instances().iter().enumerate().rev() {
                numbers[index] = self.intern(Shape::Whole {
                    name: &instance.name,
                    class: &instance.class,
                    source: instance.source.as_deref(),
                    children: instance
                        .children
                        .iter()
                        .map(|child| numbers[*child])
                        .collect(),
                });
            }

            self.trees.insert(tree.path(), numbers);
        }

        self.trees[tree.path()][usage.instance]
    }

    fn intern(&mut self, shape: Shape<'graph>) -> usize {
        let next = self.numbers.len();

        *self.numbers.entry(shape).or_insert(next)
    }
}
