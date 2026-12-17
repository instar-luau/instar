use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        mpsc::{self, Receiver, Sender},
    },
};

use instar_bridge::{ExportKind, Exports, Frontend};
use instar_core::workspace::Purpose;
use tower_lsp_server::jsonrpc::{Error, Result};

use crate::{
    configuration::Members,
    connection::Operation,
    error::failure,
    presentation::has_inline_hints,
    project::{Project, Snapshot},
};

pub(super) type Index = Arc<OnceLock<Arc<Vec<String>>>>;

pub(super) type Modules = Arc<BTreeMap<String, Option<PathBuf>>>;

#[derive(Default)]
pub(super) struct Discovery {
    pub(super) index: Option<Index>,
    pub(super) modules: Option<Modules>,
    pub(super) imports: BTreeMap<(String, String, bool), Option<String>>,
    exports: BTreeMap<String, Exports>,
    updates: Option<Receiver<Update>>,
}

impl Discovery {
    pub(super) fn changed(&mut self) {
        self.imports.clear();
        self.index = None;
        self.modules = None;
        self.updates = None;
    }

    pub(super) fn invalidate(&mut self, module: &str) {
        self.exports.retain(|target, exports| {
            target != module
                && !exports
                    .dependencies
                    .iter()
                    .any(|dependency| dependency == module)
        });
    }

    pub(super) fn apply(&mut self, is_current: bool) {
        if let Some(updates) = &self.updates {
            for update in updates.try_iter() {
                match update {
                    Update::Modules(modules) => self.modules = Some(modules),

                    Update::Exports(module, exports) => {
                        if is_current {
                            self.exports.entry(module).or_insert(exports);
                        }
                    }
                }
            }
        }

        if !is_current {
            self.updates = None;
        }
    }

    pub(super) fn exports(&self, module: &str) -> Option<&Exports> {
        self.exports.get(module)
    }

    pub(super) fn candidates(
        &mut self,
        frontend: &mut Frontend<'_>,
        module: &str,
        is_imported: bool,
        matches: impl Fn(&str) -> bool,
    ) -> Result<Option<&Exports>> {
        let Some(exports) = self.exports.get_mut(module) else {
            return Ok(None);
        };

        if is_imported
            && exports
                .members
                .iter()
                .any(|member| member.kind == ExportKind::Unresolved && matches(&member.name))
        {
            *exports = frontend.exports(module).map_err(failure)?;
        }

        Ok(Some(exports))
    }
}

enum Update {
    Modules(Modules),
    Exports(String, Exports),
}

pub(super) struct Job {
    updates: Sender<Update>,
    known: BTreeSet<String>,
    modules: Option<Modules>,
}

pub(super) fn start(project: &mut Project) -> Option<(Box<Snapshot>, Job)> {
    let imports = &project.configuration.imports;

    let needs_imports = imports.is_enabled
        && (imports.members != Members::None
            || project.discovery.index.is_none()
            || project.discovery.modules.is_none());

    if !needs_imports && !has_inline_hints(project) {
        return None;
    }

    let (updates, receiver) = mpsc::channel();
    project.discovery.updates = Some(receiver);

    Some((
        Box::new(project.capture()),
        Job {
            updates,
            known: project.discovery.exports.keys().cloned().collect(),
            modules: project.discovery.modules.clone(),
        },
    ))
}

pub(super) fn is_discoverable(project: &Project, source: &str, target: &str) -> bool {
    project
        .discovery
        .modules
        .as_ref()
        .and_then(|modules| modules.get(target))
        .is_some_and(|boundary| {
            boundary
                .as_ref()
                .is_none_or(|directory| Path::new(source).starts_with(directory))
        })
}

pub(super) fn members(project: &Project, target: &str, is_imported: bool) -> Result<bool> {
    Ok(match project.configuration.imports.members {
        Members::All => true,
        Members::None => false,
        Members::Imported => is_imported,

        Members::Project => {
            is_imported
                || project
                    .workspace
                    .imports(target)
                    .map_err(failure)?
                    .dependency_root(Path::new(target))
                    .is_none()
        }
    })
}

pub(super) fn collect(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    operation: &Operation,
    job: Job,
) -> Result<Vec<Error>> {
    let mut errors = Vec::new();

    let inline = has_inline_hints(project);
    let mut is_roblox = false;

    for (module, document) in project.documents.owned() {
        if document.version.is_none() {
            continue;
        }

        if operation.is_cancelled() {
            return Err(Error::request_cancelled());
        }

        document.analysis();

        if inline && !is_roblox {
            is_roblox = project.workspace.is_roblox(module).map_err(failure)?;
        }
    }

    if inline && let Err(error) = project.workspace.index_documentation(is_roblox) {
        errors.push(failure(error));
    }

    if !project.configuration.imports.is_enabled {
        return Ok(errors);
    }

    project.discovery.modules = job.modules;
    refresh(project, operation)?;

    if let Some(modules) = &project.discovery.modules {
        job.updates
            .send(Update::Modules(Arc::clone(modules)))
            .map_err(|_closed| Error::content_modified())?;
    }

    if project.configuration.imports.members == Members::None {
        return Ok(errors);
    }

    let sources: Vec<_> = project
        .documents
        .owned()
        .iter()
        .filter(|(_, document)| document.version.is_some())
        .map(|(module, _)| module.clone())
        .collect();

    let mut modules: BTreeMap<_, _> = project
        .discovery
        .modules
        .iter()
        .flat_map(|modules| modules.iter())
        .filter(|(_, boundary)| {
            boundary.as_ref().is_none_or(|directory| {
                sources
                    .iter()
                    .any(|source| Path::new(source).starts_with(directory))
            })
        })
        .map(|(module, _)| (module.clone(), false))
        .collect();

    for source in sources {
        for import in frontend.imports(&source).map_err(failure)? {
            if import.location.module == source {
                modules.insert(import.target, true);
            }
        }
    }

    for (module, is_imported) in modules {
        if operation.is_cancelled() {
            return Err(Error::request_cancelled());
        }

        if job.known.contains(&module) || !eligible(project, &module, is_imported)? {
            continue;
        }

        match frontend.discover(&module) {
            Ok(exports) => job
                .updates
                .send(Update::Exports(module, exports))
                .map_err(|_closed| Error::content_modified())?,

            Err(error) => errors.push(failure(error)),
        }
    }

    Ok(errors)
}

fn eligible(project: &Project, module: &str, is_imported: bool) -> Result<bool> {
    Ok(members(project, module, is_imported)?
        && project
            .workspace
            .imports(module)
            .map_err(failure)?
            .can_discover_exports(Path::new(module))
        && !project
            .workspace
            .is_excluded(module, Purpose::Index)
            .map_err(failure)?)
}

fn refresh(project: &mut Project, operation: &Operation) -> Result<()> {
    if project.discovery.modules.is_some() && project.discovery.index.is_some() {
        return Ok(());
    }

    let modules = project.index()?;
    let mut directories = BTreeMap::new();
    let mut discovery = BTreeMap::new();

    for module in modules.iter() {
        if operation.is_cancelled() {
            return Err(Error::request_cancelled());
        }

        let path = Path::new(module);
        let mut boundary = None;

        if let Some(root) = project
            .workspace
            .imports(module)
            .map_err(failure)?
            .dependency_root(path)
        {
            let mut ancestors: Vec<_> = path
                .parent()
                .into_iter()
                .flat_map(Path::ancestors)
                .take_while(|directory| *directory != root)
                .collect();

            ancestors.reverse();

            for (index, directory) in ancestors.iter().enumerate() {
                if directory
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(['.', '_']))
                {
                    boundary = Some(
                        ancestors
                            .get(index + 1)
                            .copied()
                            .unwrap_or(directory)
                            .to_path_buf(),
                    );

                    break;
                }

                let is_module = if let Some(value) = directories.get(*directory) {
                    *value
                } else {
                    let mut found = false;

                    for name in ["init.luau", "init.lua"] {
                        let entry = directory.join(name);

                        found |= project
                            .documents
                            .owned()
                            .keys()
                            .any(|module| Path::new(module) == entry);

                        match fs::metadata(&entry) {
                            Ok(metadata) => found |= metadata.is_file(),

                            Err(error)
                                if matches!(
                                    error.kind(),
                                    ErrorKind::NotFound | ErrorKind::NotADirectory
                                ) => {}

                            Err(error) => return Err(failure(error)),
                        }
                    }

                    directories.insert(directory.to_path_buf(), found);

                    found
                };

                if is_module {
                    if path.parent() != Some(directory)
                        || !matches!(
                            path.file_name().and_then(|name| name.to_str()),
                            Some("init.luau" | "init.lua")
                        )
                    {
                        boundary = Some(directory.to_path_buf());
                    }

                    break;
                }
            }
        }

        discovery.insert(module.clone(), boundary);
    }

    project.discovery.modules = Some(Arc::new(discovery));

    Ok(())
}
