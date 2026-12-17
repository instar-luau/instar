use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use figment::{Figment, providers::Serialized};
use instar_bridge::{Language, Mode};
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::{
    Error, Generators, Layers, Observations, discovery, environment::Registry, instances, paths,
};

use crate::{
    assets::Cache,
    format, lint,
    settings::{Configuration, check, defaults, imports, resolve},
};

/// Cached sources and per-directory settings keyed by canonical UTF-8 paths.
pub struct Workspace {
    pub(super) root: PathBuf,
    pub(super) files: Vec<PathBuf>,
    pub(super) overrides: Vec<String>,
    pub(super) layers: Option<Layers>,
    pub(super) scopes: RefCell<BTreeMap<PathBuf, Rc<Scope>>>,
    pub(super) filters: RefCell<BTreeMap<PathBuf, Rc<Filter>>>,
    pub(super) configuration_paths: RefCell<BTreeSet<PathBuf>>,
    missing_configurations: HashSet<PathBuf>,
    pub(super) instances: RefCell<instances::Registry>,
    pub(super) sources: RefCell<BTreeMap<String, Arc<str>>>,
    pub(super) snapshots: RefCell<BTreeMap<String, Option<Arc<str>>>>,
    pub(super) observed_paths: RefCell<BTreeSet<PathBuf>>,
    pub(super) observations: RefCell<Option<Arc<Observations>>>,
    pub(super) reload_inputs: RefCell<Option<Arc<BTreeSet<PathBuf>>>>,
    pub(super) assets: Cache,
    pub(super) environments: RefCell<Registry>,
    pub(super) cancellation: RefCell<CancellationToken>,
    pub(super) generation: Option<Generators>,
}

impl Workspace {
    /// Discover inherited settings. Explicit files replace `instar.toml` discovery, leaving
    /// native Luau settings in effect. Resolve file names and JSON overrides from the workspace
    /// root.
    ///
    /// # Errors
    /// Inaccessible root, invalid configuration or malformed selection patterns.
    pub fn new(root: &Path, files: &[PathBuf], overrides: &[String]) -> Result<Self, Error> {
        Self::open(root, files, overrides, None)
    }

    /// Share editor settings and retain the last valid version of each project file.
    ///
    /// # Errors
    /// Inaccessible root or invalid native Luau configuration.
    pub fn interactive(root: &Path, layers: Option<Layers>) -> Result<Self, Error> {
        Self::open(root, &[], &[], Some(layers.unwrap_or_default()))
    }

    /// Shared editor settings and errors, absent in batch mode.
    #[must_use]
    pub fn layers(&self) -> Option<&Layers> {
        self.layers.as_ref()
    }

    fn open(
        root: &Path,
        files: &[PathBuf],
        overrides: &[String],
        layers: Option<Layers>,
    ) -> Result<Self, Error> {
        let root = paths::directory(root)?;

        let mut workspace = Self {
            root,
            files: files.to_owned(),
            overrides: overrides.to_owned(),
            layers,
            scopes: RefCell::new(BTreeMap::new()),
            filters: RefCell::new(BTreeMap::new()),
            configuration_paths: RefCell::new(BTreeSet::new()),
            missing_configurations: HashSet::new(),
            instances: RefCell::new(instances::Registry::default()),
            sources: RefCell::new(BTreeMap::new()),
            snapshots: RefCell::new(BTreeMap::new()),
            observed_paths: RefCell::new(BTreeSet::new()),
            observations: RefCell::new(None),
            reload_inputs: RefCell::new(None),
            assets: Cache::default(),
            environments: RefCell::new(Registry::default()),
            cancellation: RefCell::new(CancellationToken::new()),
            generation: None,
        };

        workspace.load()?;

        Ok(workspace)
    }

    /// Interrupt workspace operations with this token.
    #[must_use]
    pub fn with_cancellation(self, cancellation: CancellationToken) -> Self {
        self.set_cancellation(cancellation);

        self
    }

    /// Change the token checked by subsequent synchronous operations.
    pub fn set_cancellation(&self, cancellation: CancellationToken) {
        *self.cancellation.borrow_mut() = cancellation;
    }

    /// Share running sourcemap generators across workspaces.
    #[must_use]
    pub fn with_generators(mut self, generators: Generators) -> Self {
        self.set_generators(generators);

        self
    }

    /// Replace generators and invalidate cached instance trees.
    pub fn set_generators(&mut self, generators: Generators) {
        self.generation = Some(generators);
        *self.instances.get_mut() = instances::Registry::default();
        self.reload_inputs.get_mut().take();
        self.observations.get_mut().take();
    }

    /// Refresh settings and clear caches, preserving overlays. Failed reloads retain previous
    /// scopes.
    ///
    /// # Errors
    /// Unreadable configuration, invalid settings or malformed patterns.
    pub fn reload(&mut self) -> Result<(), Error> {
        let previous = self.layers.take();
        self.layers = previous.as_ref().map(Layers::fork);

        self.load().inspect_err(|_| self.layers = previous)
    }

    fn load(&mut self) -> Result<(), Error> {
        let mut missing = HashSet::new();
        let scope = discovery::root(self, &mut missing)?;
        self.missing_configurations = missing;

        let filter = Filter {
            layers: scope.layers.clone(),
            configuration: scope.configuration.clone(),
        };

        *self.scopes.get_mut() = BTreeMap::from([(self.root.clone(), Rc::new(scope))]);
        *self.filters.get_mut() = BTreeMap::from([(self.root.clone(), Rc::new(filter))]);
        self.configuration_paths.get_mut().clear();
        *self.instances.get_mut() = instances::Registry::default();
        *self.environments.get_mut() = Registry::default();
        self.snapshots.get_mut().clear();
        self.observed_paths.get_mut().clear();
        self.reload_inputs.get_mut().take();
        self.observations.get_mut().take();

        Ok(())
    }

    /// Canonical root for relative paths.
    pub fn directory(&self) -> &Path {
        &self.root
    }

    /// Observed paths, including missing candidates and configured inputs. No disk access.
    /// Observations accumulate until a successful reload.
    pub fn dependencies(&self) -> BTreeSet<PathBuf> {
        let mut dependencies = self.reload_dependencies();
        dependencies.extend(self.observed_dependencies());

        dependencies
    }

    pub(super) fn observed_dependencies(&self) -> BTreeSet<PathBuf> {
        let mut dependencies = self.observed_paths.borrow().clone();

        dependencies.extend(
            self.scopes
                .borrow()
                .values()
                .flat_map(|scope| scope.configuration.resolve.aliases.values().cloned()),
        );

        dependencies
    }

    /// Whether discovery found no settings file at this watch candidate.
    #[must_use]
    pub fn is_missing_configuration(&self, path: &Path) -> bool {
        self.missing_configurations.contains(path)
    }

    /// Inputs whose changes require rebuilding native analysis state.
    #[must_use]
    pub fn reload_dependencies(&self) -> BTreeSet<PathBuf> {
        let mut dependencies: BTreeSet<_> = discovery::configuration_files(&self.root, &self.files)
            .into_iter()
            .collect();

        let scopes = self.scopes.borrow();

        dependencies.extend(self.configuration_paths.borrow().iter().cloned());

        for scope in scopes.values() {
            let configuration = &scope.configuration;
            dependencies.extend(configuration.resolve.sourcemaps.iter().flatten().cloned());
            dependencies.extend(configuration.environment.capabilities.iter().cloned());

            for group in &configuration.environment.groups {
                dependencies.extend(group.definitions.iter().cloned());
                dependencies.extend(group.documentation.iter().cloned());
            }
        }

        self.instances.borrow().dependencies(&mut dependencies);
        self.environments.borrow().dependencies(&mut dependencies);

        dependencies
    }

    /// Join to the root and normalize separators without disk access.
    ///
    /// # Errors
    /// The resulting path is not valid UTF-8.
    pub fn normalize(&self, path: &Path) -> Result<String, Error> {
        paths::text(&self.root.join(path))
    }

    /// Identify a `.lua` or `.luau` file on disk or in an overlay by canonical path.
    ///
    /// # Errors
    /// Missing, inaccessible, non-UTF-8 or unsupported path.
    pub fn module(&self, path: &Path) -> Result<String, Error> {
        let path = paths::identity(&self.root.join(path))?;
        let module = paths::text(&path)?;

        if !paths::is_source(&path)
            || !(self.sources.borrow().contains_key(&module)
                || paths::metadata(&path)?.is_some_and(|metadata| metadata.is_file()))
        {
            return Err(Error::Path {
                path,
                reason: "Expected a `.luau` or `.lua` source file.",
            });
        }

        Ok(module)
    }

    /// Reuse formatting options and compiled import groups for the module's directory.
    ///
    /// # Errors
    /// Unreadable or invalid inherited settings.
    pub fn formatting(&self, module: &str) -> Result<Arc<format::Prepared>, Error> {
        Ok(Arc::clone(&self.scope(Path::new(module))?.format))
    }

    /// Dependency roots and filters at the import site.
    ///
    /// # Errors
    /// Inaccessible configuration or invalid selectors.
    pub fn imports(&self, module: &str) -> Result<Arc<imports::Configuration>, Error> {
        Ok(Arc::clone(
            &self.scope(Path::new(module))?.configuration.imports,
        ))
    }

    /// Enabled rules and severities for this module.
    ///
    /// # Errors
    /// Inaccessible settings or invalid rules or parameters.
    pub fn linting(&self, module: &str) -> Result<Arc<lint::Prepared>, Error> {
        Ok(Arc::clone(&self.scope(Path::new(module))?.lint))
    }

    pub(super) fn scope(&self, module: &Path) -> Result<Rc<Scope>, Error> {
        discovery::directory(self, module.parent().unwrap_or(&self.root))
    }

    pub(super) fn filter(&self, module: &Path) -> Result<Rc<Filter>, Error> {
        discovery::filter(self, module.parent().unwrap_or(&self.root))
    }

    pub(super) fn root(&self) -> Rc<Scope> {
        Rc::clone(&self.scopes.borrow()[&self.root])
    }
}

pub(super) struct Filter {
    pub(super) layers: Figment,
    pub(super) configuration: Configuration,
}

pub(super) struct Scope {
    pub(super) layers: Figment,
    pub(super) language: Option<Language>,
    pub(super) configuration: Configuration,
    pub(super) format: Arc<format::Prepared>,
    pub(super) lint: Arc<lint::Prepared>,
    pub(super) symbols: RefCell<BTreeMap<Option<String>, super::SymbolOutcome>>,
}

impl Scope {
    pub(super) fn new(
        base: &Path,
        layers: Figment,
        language: Option<Language>,
        overrides: &[String],
    ) -> Result<Self, Error> {
        let mut settings = defaults();

        if let Some(language) = &language {
            let mode = match language.mode() {
                Mode::Strict => check::Mode::Strict,
                Mode::NonStrict => check::Mode::NonStrict,
                Mode::NoCheck => check::Mode::NoCheck,
            };

            settings = settings.merge(Serialized::defaults(json!({
                "check": { "mode": mode },
                "environment": { "globals": language.globals() },
                "resolve": { "aliases": language.aliases() },
            })));
        }

        let configuration = resolve(base, settings.merge(layers.clone()), overrides)
            .map_err(Error::Configuration)?;

        let format = format::Prepared::new(&configuration.format).map_err(|mut error| {
            error.path.insert(0, "format".to_owned());

            Error::Configuration(error)
        })?;

        let lint = lint::Prepared::new(&configuration.lint, configuration.check.mode).map_err(
            |mut error| {
                error.path.insert(0, "lint".to_owned());

                Error::Configuration(error)
            },
        )?;

        Ok(Self {
            layers,
            language,
            configuration,
            format: Arc::new(format),
            lint: Arc::new(lint),
            symbols: RefCell::default(),
        })
    }
}
