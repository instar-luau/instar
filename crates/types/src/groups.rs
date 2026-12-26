use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use instar_project::{Classes, Project, Runtime};

use super::{Error, graph::Graph, shapes::Shapes};

pub(crate) fn groups(
    project: &Project,
    classes: &dyn Classes,
    graph: &Graph,
) -> Result<Vec<usize>, Error> {
    let mut seen = HashSet::new();

    let shared: HashSet<&Path> = graph
        .units
        .iter()
        .flatten()
        .map(|unit| unit.module.path.as_path())
        .filter(|path| !seen.insert(*path))
        .collect();

    if shared.is_empty() {
        return Ok((0..graph.units.len()).collect());
    }

    let mut shapes = Shapes::default();
    let mut numbers = HashMap::new();
    let mut groups = Vec::with_capacity(graph.units.len());

    for (position, unit) in graph.units.iter().enumerate() {
        let script = unit
            .as_ref()
            .filter(|unit| shared.contains(unit.module.path.as_path()))
            .and_then(|unit| Some((unit, unit.module.location.as_ref()?)));

        let key = if let Some((unit, location)) = script {
            let seen = project
                .usages(&unit.module, classes)?
                .into_iter()
                .map(|usage| (usage.depth, shapes.number(location, usage)))
                .collect::<Vec<_>>();

            let is_module = location.get().class == "ModuleScript";
            let runtime = Runtime::of(location);

            (
                Some((unit.module.path.as_path(), is_module, runtime, seen)),
                None,
            )
        } else {
            (None, Some(position))
        };

        let next = numbers.len();
        groups.push(*numbers.entry(key).or_insert(next));
    }

    let mut count = numbers.len();

    loop {
        let mut numbers = HashMap::new();

        let refined = graph
            .units
            .iter()
            .zip(&groups)
            .map(|(unit, group)| {
                let imports = unit
                    .iter()
                    .flat_map(|unit| &unit.imports)
                    .map(|(_, target)| target.map_or(usize::MAX, |target| groups[target]));

                let next = numbers.len();

                *numbers
                    .entry(imports.chain([*group]).collect::<Vec<_>>())
                    .or_insert(next)
            })
            .collect();

        groups = refined;

        if numbers.len() == count {
            return Ok(separate(project, graph, groups));
        }

        count = numbers.len();
    }
}

fn separate(project: &Project, graph: &Graph, mut groups: Vec<usize>) -> Vec<usize> {
    let open: HashSet<&Path> = project.open_files().map(|(path, _)| path).collect();
    let mut next = groups.len();

    for (unit, group) in graph.units.iter().zip(&mut groups) {
        if unit
            .as_ref()
            .is_some_and(|unit| open.contains(unit.module.path.as_path()))
        {
            *group = next;
            next += 1;
        }
    }

    groups
}
