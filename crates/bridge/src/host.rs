use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
};

use cxx::Exception;

use crate::{
    bridge::{self, bindings},
    configuration::Configuration,
    environment::Environment,
    error::{Error, HostError, Operation},
    flags::Flag,
    instances::Instance,
};

/// Supplies source and settings. Luau treats host module keys as opaque.
pub trait Host {
    /// Resolve a lowercase alias without `@`. Unknown aliases return `Missing`.
    ///
    /// # Errors
    /// Cannot inspect the configuration or alias target.
    fn alias(&self, module: &str, name: &str) -> Result<Navigation, HostError>;

    /// List visible aliases for path completion.
    ///
    /// # Errors
    /// Cannot load the module's alias configuration.
    fn aliases(&self, module: &str) -> Result<Vec<String>, HostError>;

    /// Resolve one path component. Multiple matches return `Ambiguous`.
    ///
    /// # Errors
    /// Cannot inspect the possible targets.
    fn child(&self, module: &str, name: &str) -> Result<Navigation, HostError>;

    /// List next components for `require` completion.
    ///
    /// # Errors
    /// Cannot enumerate the directory or instance children.
    fn children(&self, module: &str) -> Result<Vec<String>, HostError>;

    /// Supply settings after inheritance and overrides.
    ///
    /// # Errors
    /// Cannot resolve settings, environment or instance locations.
    fn configuration(&self, module: &str) -> Result<Configuration, HostError>;

    /// Load declarations and permissions by configuration key.
    ///
    /// # Errors
    /// Unknown key or inaccessible declarations.
    fn environment(&self, name: &str) -> Result<Environment, HostError>;

    /// Supply process-wide flags shared by all modules.
    ///
    /// # Errors
    /// Cannot read the frontend's configuration.
    fn flags(&self) -> Result<BTreeMap<String, Flag>, HostError>;

    /// List instances root first, with every parent before its children.
    ///
    /// # Errors
    /// Unknown hierarchy or unavailable instance data.
    fn hierarchy(&self, name: &str) -> Result<Vec<Instance>, HostError>;

    /// Follow `..`, returning `Missing` at the root.
    ///
    /// # Errors
    /// Cannot inspect or identify the parent.
    fn parent(&self, module: &str) -> Result<Navigation, HostError>;

    /// Read the current snapshot. Absent modules return `None`.
    ///
    /// # Errors
    /// Cannot read or decode an existing source.
    fn source(&self, module: &str) -> Result<Option<String>, HostError>;
}

/// Outcome of resolving one path component.
#[derive(Clone, Debug)]
pub enum Navigation {
    /// Continue from this host key.
    Found(String),

    /// No matching target.
    Missing,

    /// Multiple matching targets.
    Ambiguous,
}

/// Checking events for modules requiring work.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Progress<'module> {
    /// Luau is preparing this module's scope.
    Started(&'module str),

    /// Luau finished checking this module.
    Finished(&'module str),

    /// Progress within the current batch.
    Advanced {
        /// Modules checked so far.
        completed: usize,
        /// Modules scheduled for rechecking.
        total: usize,
    },
}

/// Preserves host callback errors across the native boundary.
pub struct Context<'host> {
    host: &'host dyn Host,
    error: Cell<Option<HostError>>,
    navigation: RefCell<HashMap<(Operation, String, String), Navigation>>,
    progress: Option<&'host dyn Fn(Progress<'_>) -> bool>,
}

impl<'host> Context<'host> {
    /// Borrow the host for source reads and navigation.
    pub fn new(host: &'host dyn Host) -> Self {
        let error = Cell::new(None);

        Self {
            host,
            error,
            navigation: RefCell::new(HashMap::new()),
            progress: None,
        }
    }

    /// Return `false` from the progress callback to interrupt analysis.
    #[must_use]
    pub fn with_progress(mut self, progress: &'host dyn Fn(Progress<'_>) -> bool) -> Self {
        self.progress = Some(progress);

        self
    }

    /// List builtins with the host and module flags applied.
    ///
    /// # Errors
    /// Invalid, inconsistent or conflicting flags, or registry initialization failure.
    pub fn builtins(&self, flags: BTreeMap<String, Flag>) -> Result<Vec<bindings::Builtin>, Error> {
        let settings = bridge::flags(self.host.flags().map_err(Error::Host)?);
        let scoped = bridge::flags(flags);

        let mut symbols = Vec::new();

        let is_available = self.complete(bindings::builtins(
            &bindings::BuiltinFlags {
                settings: &settings,
                scoped: &scoped,
            },
            &mut symbols,
        ))?;

        if is_available {
            Ok(symbols)
        } else {
            Err(Error::FlagsBusy)
        }
    }

    pub(crate) fn alias(
        &self,
        module: &str,
        name: &str,
        destination: &mut String,
    ) -> Result<bindings::Status, &'static str> {
        self.navigate(
            (Operation::Alias, module, name),
            || self.host.alias(module, name),
            destination,
        )
    }

    pub(crate) fn aliases(&self, module: &str) -> Result<Vec<String>, &'static str> {
        self.capture(self.host.aliases(module))
    }

    pub(crate) fn child(
        &self,
        module: &str,
        name: &str,
        destination: &mut String,
    ) -> Result<bindings::Status, &'static str> {
        self.navigate(
            (Operation::Child, module, name),
            || self.host.child(module, name),
            destination,
        )
    }

    pub(crate) fn children(&self, module: &str) -> Result<Vec<String>, &'static str> {
        self.capture(self.host.children(module))
    }

    pub(crate) fn configuration(
        &self,
        module: &str,
    ) -> Result<bindings::Configuration, &'static str> {
        self.capture(self.host.configuration(module))
            .map(Into::into)
    }

    pub(crate) fn environment(&self, name: &str) -> Result<bindings::Environment, &'static str> {
        self.capture(self.host.environment(name)).map(Into::into)
    }

    pub(crate) fn flags(&self) -> Result<Vec<bindings::Flag>, &'static str> {
        self.capture(self.host.flags()).map(bridge::flags)
    }

    pub(crate) fn hierarchy(&self, name: &str) -> Result<Vec<bindings::Instance>, &'static str> {
        self.capture(self.host.hierarchy(name))
            .map(|instances| instances.into_iter().map(Into::into).collect())
    }

    pub(crate) fn parent(
        &self,
        module: &str,
        destination: &mut String,
    ) -> Result<bindings::Status, &'static str> {
        self.navigate(
            (Operation::Parent, module, ""),
            || self.host.parent(module),
            destination,
        )
    }

    pub(crate) fn source(&self, module: &str) -> Result<bindings::Text, &'static str> {
        self.capture(self.host.source(module)).map(Into::into)
    }

    pub(crate) fn progress(&self, module: &str, is_completed: bool) -> bool {
        self.progress.is_none_or(|progress| {
            progress(if is_completed {
                Progress::Finished(module)
            } else {
                Progress::Started(module)
            })
        })
    }

    pub(crate) fn advance(&self, completed: usize, total: usize) -> bool {
        self.progress
            .is_none_or(|progress| progress(Progress::Advanced { completed, total }))
    }

    pub(crate) fn complete<Value>(&self, result: Result<Value, Exception>) -> Result<Value, Error> {
        self.navigation.borrow_mut().clear();

        match self.error.take() {
            Some(error) => Err(Error::Host(error)),

            None => result.map_err(|exception| Error::Native {
                reason: exception.what().to_owned(),
            }),
        }
    }

    fn capture<Value>(&self, result: Result<Value, HostError>) -> Result<Value, &'static str> {
        result.map_err(|error| {
            self.error.set(Some(error));

            "Host callback failed."
        })
    }

    fn navigate(
        &self,
        identity: (Operation, &str, &str),
        lookup: impl FnOnce() -> Result<Navigation, HostError>,
        destination: &mut String,
    ) -> Result<bindings::Status, &'static str> {
        let key = (identity.0, identity.1.to_owned(), identity.2.to_owned());
        let cached = self.navigation.borrow().get(&key).cloned();

        let navigation = if let Some(navigation) = cached {
            navigation
        } else {
            let navigation = self.capture(lookup())?;
            self.navigation.borrow_mut().insert(key, navigation.clone());

            navigation
        };

        let status = match navigation {
            Navigation::Found(module) => {
                *destination = module;

                bindings::Status::Found
            }

            Navigation::Missing => bindings::Status::Missing,
            Navigation::Ambiguous => bindings::Status::Ambiguous,
        };

        Ok(status)
    }
}
