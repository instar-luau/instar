use std::{
    collections::{BTreeMap, BTreeSet},
    iter,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use rayon::iter::{IntoParallelIterator as _, IntoParallelRefIterator as _, ParallelIterator as _};

use super::{
    binary,
    manifest::{Entry, Malformed, Manifest, Metadata, Model, Target, decode},
    markup,
    node::{Context, Node},
    rules::{Compiled, Kind, Rules},
    tree::Tree,
};

use crate::{
    Error, Origin, Problem,
    disk::{Disk, Found, Listing},
    paths::{failure, name},
};

pub(crate) const PROJECTS: [&str; 2] = ["default.project.json", "default.project.jsonc"];
const SCRIPT: &str = "Script";
const METADATA: [&str; 2] = ["init.meta.json", "init.meta.jsonc"];

const SOURCES: [(&str, Kind); 9] = [
    ("init.luau", Kind::ModuleScript),
    ("init.lua", Kind::ModuleScript),
    ("init.server.luau", Kind::ServerScript),
    ("init.server.lua", Kind::ServerScript),
    ("init.client.luau", Kind::ClientScript),
    ("init.client.lua", Kind::ClientScript),
    ("init.plugin.lua", Kind::PluginScript),
    ("init.plugin.luau", Kind::PluginScript),
    ("init.csv", Kind::Csv),
];

#[derive(Default)]
pub(crate) struct Rojo {
    pub(crate) trees: Vec<Arc<Tree>>,
    pub(crate) problems: Vec<Problem>,
}

struct Built {
    tree: Result<Option<Tree>, Failure>,
    included: BTreeSet<PathBuf>,
}

enum Failure {
    Problem(Problem),
    Error(Error),
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Error(error)
    }
}

impl Rojo {
    pub(crate) fn build(
        disk: &Disk,
        projects: &[PathBuf],
        previous: &[Arc<Tree>],
    ) -> Result<Self, Error> {
        let mut depths = BTreeMap::<_, Vec<_>>::new();

        for project in projects {
            depths
                .entry(project.components().count())
                .or_default()
                .push(project.as_path());
        }

        let mut included = BTreeSet::new();
        let mut trees = Vec::new();
        let mut problems = Vec::new();

        let compiled = Compiled::default();

        for mut projects in depths.into_values() {
            projects.retain(|project| !included.contains(*project));

            let built: Vec<_> = projects
                .par_iter()
                .map(|project| Builder::new(disk, &compiled).build(project))
                .collect();

            for (project, built) in projects.iter().zip(built) {
                included.extend(built.included);
                let previous = previous.iter().find(|tree| tree.path() == *project);

                match built.tree {
                    Ok(Some(tree)) => trees.push(match previous {
                        Some(previous) if **previous == tree => Arc::clone(previous),
                        _ => Arc::new(tree),
                    }),

                    Ok(None) => {}

                    Err(Failure::Problem(problem)) => {
                        trees.extend(previous.cloned());
                        problems.push((project.to_path_buf(), problem));
                    }

                    Err(Failure::Error(error)) => return Err(error),
                }
            }
        }

        trees.retain(|tree| !included.contains(tree.path()));
        problems.retain(|(project, _)| !included.contains(project));

        Ok(Self {
            trees,
            problems: problems.into_iter().map(|(_, problem)| problem).collect(),
        })
    }
}

struct Location {
    logical: PathBuf,
    found: Found,
}

#[derive(Clone, Copy)]
struct Containing<'path> {
    path: &'path Path,
    outer: Option<&'path Self>,
}

fn contains(containing: Option<&Containing<'_>>, path: &Path) -> bool {
    iter::successors(containing, |containing| containing.outer)
        .any(|containing| containing.path == path)
}

struct Project<'project> {
    containing: Containing<'project>,
    directory: &'project Path,
    rules: Rules,
}

struct Builder<'disk> {
    disk: &'disk Disk,
    compiled: &'disk Compiled,
    included: Mutex<BTreeSet<PathBuf>>,
}

impl<'disk> Builder<'disk> {
    fn new(disk: &'disk Disk, compiled: &'disk Compiled) -> Self {
        Self {
            disk,
            compiled,
            included: Mutex::default(),
        }
    }

    fn build(self, project: &Path) -> Built {
        let location = Location {
            logical: project.to_owned(),
            found: Found {
                path: project.to_owned(),
                is_directory: false,
            },
        };

        let tree = self
            .file(&Rules::default(), &location, None)
            .and_then(|root| match root.filter(Node::has_scripts) {
                Some(root) => Ok(Some(Tree::new(project, Some(&root), &|path| {
                    Ok::<_, Failure>(path.to_owned())
                })?)),

                None => Ok(None),
            });

        let mut included = self
            .included
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);

        included.remove(project);

        Built { tree, included }
    }

    fn file(
        &self,
        rules: &Rules,
        location: &Location,
        containing: Option<&Containing<'_>>,
    ) -> Result<Option<Node>, Failure> {
        let file = name(&location.logical);

        if SOURCES.iter().any(|(source, _)| *source == file) {
            return Ok(None);
        }

        let Some((kind, name)) = rules.classify(&location.logical, file) else {
            return Ok(None);
        };

        let path = &location.found.path;

        match kind {
            Kind::Ignore => Ok(None),
            Kind::Project => self.project(rules, location, name, containing),

            Kind::JsonModel | Kind::Rbxm | Kind::Rbxmx => {
                Ok(model(self.disk, kind, path)?.map(|node| Node {
                    name: name.to_owned(),
                    ..node
                }))
            }

            _ => {
                let mut node = Node {
                    name: name.to_owned(),
                    class: class(kind, rules).to_owned(),
                    file_paths: vec![path.clone()],
                    context: context(kind, rules),
                    ..Node::default()
                };

                if node.class == SCRIPT
                    && let Some(metadata) = self.metadata(location, name)?
                {
                    apply(&mut node, metadata);
                }

                Ok(Some(node))
            }
        }
    }

    /// Returns what the file beside a script says about its instance.
    fn metadata(&self, location: &Location, name: &str) -> Result<Option<Metadata>, Error> {
        for extension in ["meta.json", "meta.jsonc"] {
            let path = location
                .logical
                .with_file_name(format!("{name}.{extension}"));

            if let Some(found) = self.disk.find(&path)? {
                return self.read(&found.path);
            }
        }

        Ok(None)
    }

    fn read(&self, path: &Path) -> Result<Option<Metadata>, Error> {
        let text = self.disk.read_text(path).map_err(failure(path))?;

        Ok(match decode(&text) {
            Ok(metadata) => Some(metadata),

            Err(Malformed { message, .. }) => {
                tracing::warn!(path = %path.display(), message, "Ignoring invalid instance metadata.");

                None
            }
        })
    }

    fn project(
        &self,
        rules: &Rules,
        location: &Location,
        name: &str,
        containing: Option<&Containing<'_>>,
    ) -> Result<Option<Node>, Failure> {
        let path = &location.found.path;

        if contains(containing, path) {
            return Err(problem(path, "This project includes itself."));
        }

        self.included
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.clone());

        let text = self.disk.read_text(path).map_err(failure(path))?;

        let manifest: Manifest = decode(&text).map_err(|Malformed { range, message }| {
            Failure::Problem(Problem {
                origin: Origin::Instances,
                path: Some(path.clone()),
                range,
                message,
            })
        })?;

        let directory = location.logical.parent().expect("project has no folder");

        let rules = rules
            .nested(directory, &manifest, self.compiled)
            .map_err(|error| problem(path, error.to_string()))?;

        let folder = PROJECTS
            .contains(&self::name(&location.logical))
            .then(|| self::name(directory))
            .filter(|folder| !folder.is_empty());

        let name = manifest
            .name
            .as_deref()
            .unwrap_or_else(|| folder.unwrap_or(name));

        let project = Project {
            containing: Containing {
                path,
                outer: containing,
            },
            directory,
            rules,
        };

        self.entry(&project, name, &manifest.tree, None)
    }

    fn entry(
        &self,
        project: &Project<'_>,
        name: &str,
        entry: &Entry,
        parent: Option<&str>,
    ) -> Result<Option<Node>, Failure> {
        let found = match &entry.target {
            Some(Target::Required(path) | Target::Optional { optional: path }) => {
                self.target(project, path)?
            }

            None => None,
        };

        let actual = found.as_ref().map(|node| node.class.as_str());

        let class = match (entry.class.as_deref(), actual) {
            (Some(class), None | Some("Folder")) => class,

            (Some(class), Some(actual)) => {
                return Err(problem(
                    project.containing.path,
                    format!(
                        "`{name}` has `$className` `{class}`, but its `$path` is a `{actual}`."
                    ),
                ));
            }

            (None, Some(actual)) if actual != "Folder" => actual,
            (None, _) if is_inferred(name, parent) => name,
            (None, Some(actual)) => actual,

            (None, None) => {
                return match &entry.target {
                    Some(Target::Optional { .. }) => Ok(None),

                    Some(Target::Required(path)) => Err(problem(
                        project.containing.path,
                        format!("`$path` `{}` is missing or unsupported.", path.display()),
                    )),

                    None => Err(problem(
                        project.containing.path,
                        format!("`{name}` needs a `$className` or `$path`."),
                    )),
                };
            }
        }
        .to_owned();

        let found = found.unwrap_or_default();

        let mut node = Node {
            name: name.to_owned(),
            class,
            context: entry.properties.context.or(found.context),
            ..found
        };

        for (name, child) in &entry.children {
            let child = self.entry(project, name, child, Some(&node.class))?;
            node.children.extend(child);
        }

        Ok(Some(node))
    }

    fn target(&self, project: &Project<'_>, path: &Path) -> Result<Option<Node>, Failure> {
        let logical = project.directory.join(path);

        let Some(found) = self.disk.find(&logical)? else {
            return Ok(None);
        };

        self.location(
            &project.rules,
            &Location { logical, found },
            &project.containing,
        )
    }

    fn location(
        &self,
        rules: &Rules,
        location: &Location,
        containing: &Containing<'_>,
    ) -> Result<Option<Node>, Failure> {
        if location.found.is_directory {
            self.directory(rules, location, containing)
        } else {
            self.file(rules, location, Some(containing))
        }
    }

    fn directory(
        &self,
        rules: &Rules,
        location: &Location,
        containing: &Containing<'_>,
    ) -> Result<Option<Node>, Failure> {
        let path = &location.found.path;

        if contains(Some(containing), path) {
            return Ok(None);
        }

        let Some(listing) = self.disk.list(path)? else {
            return Ok(None);
        };

        let containing = Containing {
            path,
            outer: Some(containing),
        };

        self.contents(rules, location, &listing, &containing)
    }

    fn contents(
        &self,
        rules: &Rules,
        location: &Location,
        listing: &Listing,
        containing: &Containing<'_>,
    ) -> Result<Option<Node>, Failure> {
        let directory = &location.found.path;

        let name = location
            .logical
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| problem(&location.logical, "Rojo needs a path that ends in a name."))?;

        if let Some(project) = PROJECTS.iter().find(|name| listing.get(name).is_some()) {
            return match self.within(location, listing, project)? {
                Some(project) => self.project(rules, &project, name, Some(containing)),
                None => Ok(None),
            };
        }

        let mut node = Node {
            name: name.to_owned(),
            class: "Folder".to_owned(),
            ..Node::default()
        };

        for (source, kind) in SOURCES {
            if listing.get(source).is_none() {
                continue;
            }

            if node.file_paths.is_empty() {
                class(kind, rules).clone_into(&mut node.class);
                node.context = context(kind, rules);
            }

            node.file_paths.push(directory.join(source));
        }

        let children: Vec<_> = listing
            .names()
            .into_par_iter()
            .map(|(name, _)| {
                if rules.is_ignored(&location.logical.join(&**name)) {
                    return Ok(None);
                }

                match self.within(location, listing, name)? {
                    Some(child) => self.location(rules, &child, containing),
                    None => Ok(None),
                }
            })
            .collect();

        for child in children {
            node.children.extend(child?);
        }

        for name in METADATA.iter().filter(|name| listing.get(name).is_some()) {
            if let Some(metadata) = self.read(&directory.join(name))? {
                apply(&mut node, metadata);
            }
        }

        Ok(Some(node))
    }

    fn within(
        &self,
        location: &Location,
        listing: &Listing,
        name: &str,
    ) -> Result<Option<Location>, Error> {
        let found = self.disk.entry(&location.found.path, listing, name)?;

        Ok(found.map(|found| Location {
            logical: location.logical.join(name),
            found,
        }))
    }
}

fn apply(node: &mut Node, metadata: Metadata) {
    if let Some(class) = metadata.class.filter(|_| node.class == "Folder") {
        node.class = class;
    }

    node.context = metadata.properties.context.or(node.context);
}

fn problem(path: &Path, message: impl Into<String>) -> Failure {
    Failure::Problem(Problem {
        origin: Origin::Instances,
        path: Some(path.to_owned()),
        range: 0..0,
        message: message.into(),
    })
}

fn is_inferred(name: &str, parent: Option<&str>) -> bool {
    match parent {
        Some("DataModel") => true,

        Some("StarterPlayer") => {
            matches!(name, "StarterPlayerScripts" | "StarterCharacterScripts")
        }

        Some("Workspace") => name == "Terrain",
        _ => false,
    }
}

fn context(kind: Kind, rules: &Rules) -> Option<Context> {
    match kind {
        Kind::RunContextServerScript => Some(Context::Server),
        Kind::RunContextClientScript => Some(Context::Client),
        Kind::PluginScript => Some(Context::Plugin),
        Kind::ServerScript if !rules.has_legacy_scripts => Some(Context::Server),
        Kind::ClientScript if !rules.has_legacy_scripts => Some(Context::Client),
        _ => None,
    }
}

fn class(kind: Kind, rules: &Rules) -> &'static str {
    match kind {
        Kind::ClientScript if rules.has_legacy_scripts => "LocalScript",
        Kind::LegacyClientScript => "LocalScript",

        Kind::ServerScript
        | Kind::ClientScript
        | Kind::PluginScript
        | Kind::LegacyServerScript
        | Kind::RunContextServerScript
        | Kind::RunContextClientScript => SCRIPT,

        Kind::ModuleScript | Kind::Json | Kind::Toml | Kind::Yaml => "ModuleScript",
        Kind::Csv => "LocalizationTable",
        Kind::Text => "StringValue",

        Kind::Project | Kind::JsonModel | Kind::Rbxm | Kind::Rbxmx | Kind::Ignore => "Folder",
    }
}

fn model(disk: &Disk, kind: Kind, path: &Path) -> Result<Option<Node>, Error> {
    let bytes = disk.read(path).map_err(failure(path))?;

    let model = match kind {
        Kind::Rbxm => binary::parse(&bytes).map(Some),
        Kind::Rbxmx => markup::parse(&String::from_utf8_lossy(&bytes)).map(Some),
        _ if bytes.trim_ascii().is_empty() => Ok(None),

        _ => decode::<Model>(&String::from_utf8_lossy(&bytes))
            .map(|model| Some(model.into()))
            .map_err(|error| error.message),
    };

    Ok(model.unwrap_or_else(|message| {
        tracing::warn!(path = %path.display(), message, "Could not read a model.");

        None
    }))
}
