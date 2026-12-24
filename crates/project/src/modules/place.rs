use std::path::{Path, PathBuf};

use super::Module;

use crate::{
    Error,
    disk::Disk,
    instances::Location,
    paths::{is_source, name},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Place {
    File {
        path: PathBuf,

        source: Option<PathBuf>,
    },

    Instance(Location),
}

impl Place {
    pub(crate) fn find(disk: &Disk, path: &Path) -> Result<Option<Self>, Error> {
        let mut found = Vec::new();

        if name(path) != "init" {
            for extension in ["luau", "lua"] {
                let mut file = path.as_os_str().to_owned();
                file.push(".");
                file.push(extension);
                found.extend(disk.find_file(Path::new(&file))?);
            }
        }

        let directory = disk.find(path)?.filter(|found| found.is_directory);

        Ok(match (found.as_slice(), directory) {
            ([source], None) => Some(Self::file(source)),

            ([], Some(directory)) => match initial(disk, &directory.path)?.as_slice() {
                [] => Some(Self::File {
                    path: directory.path,
                    source: None,
                }),

                [source] => Some(Self::File {
                    path: directory.path,
                    source: Some(source.clone()),
                }),

                _ => None,
            },

            _ => None,
        })
    }

    pub(crate) fn file(source: &Path) -> Self {
        let is_initial = source.file_stem().is_some_and(|stem| stem == "init");

        Self::File {
            path: match source.parent() {
                Some(parent) if is_initial => parent.to_owned(),
                _ if is_source(source) => source.with_extension(""),
                _ => source.to_owned(),
            },
            source: Some(source.to_owned()),
        }
    }

    pub(crate) fn parent(&self, disk: &Disk) -> Result<Option<Self>, Error> {
        match self {
            Self::File { path, .. } => {
                let Some(parent) = path.parent() else {
                    return Ok(None);
                };

                let Some(parent) = disk.find(parent)?.filter(|parent| parent.is_directory) else {
                    return Ok(None);
                };

                let mut sources = initial(disk, &parent.path)?;

                Ok(Some(Self::File {
                    path: parent.path,
                    source: if sources.len() == 1 {
                        sources.pop()
                    } else {
                        None
                    },
                }))
            }

            Self::Instance(location) => Ok(location
                .get()
                .parent
                .map(|parent| Self::Instance(location.with(parent)))),
        }
    }

    pub(crate) fn child(&self, disk: &Disk, name: &str) -> Result<Option<Self>, Error> {
        match self {
            Self::File { path, .. } => Self::find(disk, &path.join(name)),

            Self::Instance(location) => Ok(location
                .tree
                .child(location.instance, name)
                .map(|child| Self::Instance(location.with(child)))),
        }
    }

    pub(crate) fn children(&self, disk: &Disk) -> Result<Vec<String>, Error> {
        let mut names: Vec<_> = match self {
            Self::File { path, .. } => {
                let Some(listing) = disk.list(path)? else {
                    return Ok(Vec::new());
                };

                listing
                    .iter()
                    .filter_map(|(name, _)| {
                        let path = Path::new(name);

                        if is_source(path) {
                            path.file_stem()?.to_str().filter(|stem| *stem != "init")
                        } else {
                            Some(name)
                        }
                    })
                    .map(str::to_owned)
                    .collect()
            }

            Self::Instance(location) => {
                let instances = location.tree.instances();

                location
                    .get()
                    .children
                    .iter()
                    .map(|child| instances[*child].name.clone())
                    .collect()
            }
        };

        names.sort_unstable();
        names.dedup();

        Ok(names)
    }

    pub(crate) fn module(&self) -> Option<Module> {
        match self {
            Self::File { source, .. } => Some(Module {
                path: source.clone()?,
                location: None,
            }),

            Self::Instance(location) => {
                let instance = location.get();

                (instance.class == "ModuleScript").then_some(Module {
                    path: instance.source.clone()?,
                    location: Some(location.clone()),
                })
            }
        }
    }

    pub(crate) fn path_to(&self, target: &Self) -> Option<String> {
        match (self, target) {
            (Self::File { path, .. }, Self::File { path: target, .. }) => {
                let names: Option<Vec<_>> = target
                    .strip_prefix(path)
                    .ok()?
                    .iter()
                    .map(|name| name.to_str())
                    .collect();

                Some(names?.join("/"))
            }

            (Self::Instance(location), Self::Instance(target)) => {
                let instances = target.tree.instances();
                let mut names = Vec::new();
                let mut current = target.clone();

                while current != *location {
                    names.push(instances[current.instance].name.as_str());
                    current = current.with(current.get().parent?);
                }

                names.reverse();

                Some(names.join("/"))
            }

            _ => None,
        }
    }
}

fn initial(disk: &Disk, directory: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut sources = Vec::new();

    for name in ["init.luau", "init.lua"] {
        sources.extend(disk.find_file(&directory.join(name))?);
    }

    Ok(sources)
}
