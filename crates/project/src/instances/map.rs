use std::path::Path;

use super::{node::Node, tree::Tree};
use crate::{Error, Origin, Problem, disk::Disk, paths::join};

pub(crate) fn read(disk: &Disk, path: &Path, base: &Path) -> Result<Tree, Problem> {
    let problem = |message: String| Problem {
        origin: Origin::Instances,
        path: Some(path.to_owned()),
        range: 0..0,
        message,
    };

    let text = disk
        .text(path)
        .map_err(|error| problem(error.to_string()))?;

    let root: Option<Node> =
        serde_json::from_str(&text).map_err(|error| problem(error.to_string()))?;

    Tree::new(path, root.as_ref(), &|path| {
        let path = join(base, path);
        let found = disk.find(&path)?;

        Ok(found.map_or(path, |found| found.path))
    })
    .map_err(|error: Error| problem(error.to_string()))
}
