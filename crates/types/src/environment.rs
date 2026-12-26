use std::{
    error,
    path::{Path, PathBuf},
    sync::Arc,
};

use instar_project::{Classes, Project, Security, Settings, text};
use serde::{Deserialize, Serialize};

use super::{
    Error,
    bridge::native::{self, Class, Deprecation, Enumeration, Restriction},
};

/// What Roblox declares to scripts with some level of security.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Roblox {
    /// Luau declarations of classes, data types, and globals.
    pub declarations: Arc<str>,

    /// Members of `Enum`.
    pub enumerations: Vec<Enumeration>,

    /// Permissions of classes.
    pub classes: Vec<Class>,

    /// Class members that scripts should no longer use.
    pub deprecations: Vec<Deprecation>,

    /// Classes and members that only work on one side of a running game.
    #[serde(default)]
    pub restrictions: Vec<Restriction>,

    /// Names that `BrickColor.new` accepts.
    pub palette: Vec<String>,
}

/// Source of what Roblox declares.
pub trait Assets: Classes + Sync {
    /// Returns what scripts with some level of security see. The same input has the same result.
    ///
    /// # Errors
    /// The declarations are unavailable.
    fn roblox(
        &self,
        security: Security,
    ) -> Result<Arc<Roblox>, Box<dyn error::Error + Send + Sync>>;

    /// Returns a file with the declarations, for people who want to read them.
    fn declarations(&self, security: Security) -> Option<PathBuf>;
}

/// Prefix of the symbols that custom declarations define.
pub const CUSTOM: &str = "@project";

#[derive(Eq, PartialEq)]
struct Declaration {
    path: PathBuf,
    text: Arc<str>,
}

#[derive(Clone)]
pub(crate) struct Library {
    pub(crate) path: PathBuf,
    pub(crate) text: Arc<str>,
}

pub(crate) struct Environment {
    security: Security,
    roblox: Option<Arc<Roblox>>,
    declarations: Vec<Declaration>,
}

impl PartialEq for Environment {
    fn eq(&self, other: &Self) -> bool {
        self.roblox.as_ref().map(Arc::as_ptr) == other.roblox.as_ref().map(Arc::as_ptr)
            && self.declarations == other.declarations
    }
}

impl Environment {
    pub(crate) fn read(
        project: &Project,
        settings: &Settings,
        is_roblox: bool,
        assets: &dyn Assets,
    ) -> Result<Self, Error> {
        let environment = &settings.environment;

        let roblox = is_roblox
            .then(|| assets.roblox(environment.security))
            .transpose()
            .map_err(Error::Roblox)?;

        let declarations = environment
            .definitions
            .iter()
            .map(|path| {
                Ok(Declaration {
                    path: path.clone(),
                    text: project.contents(path)?,
                })
            })
            .collect::<Result<_, Error>>()?;

        Ok(Self {
            security: environment.security,
            roblox,
            declarations,
        })
    }

    pub(crate) fn libraries(
        &self,
        name: &str,
        assets: &dyn Assets,
    ) -> Result<Vec<(String, Library)>, Error> {
        let roblox = self.roblox.as_ref().and_then(|roblox| {
            let library = Library {
                path: assets.declarations(self.security)?,
                text: Arc::clone(&roblox.declarations),
            };

            Some(Ok((format!("@roblox/{name}"), library)))
        });

        let custom = self.declarations.iter().map(|declaration| {
            let library = Library {
                path: declaration.path.clone(),
                text: Arc::clone(&declaration.text),
            };

            Ok((text(&declaration.path)?, library))
        });

        roblox.into_iter().chain(custom).collect()
    }

    pub(crate) fn text(&self, path: &Path) -> Option<Arc<str>> {
        self.declarations
            .iter()
            .find(|declaration| declaration.path == path)
            .map(|declaration| Arc::clone(&declaration.text))
    }

    fn classes(&self) -> &[Class] {
        self.roblox.as_deref().map_or(&[], |roblox| &roblox.classes)
    }

    pub(crate) fn declare(
        &self,
        program: &mut cxx::UniquePtr<native::Program>,
        name: &str,
    ) -> Result<Vec<native::Report>, Error> {
        let roblox = self.roblox.as_deref();

        let paths = self
            .declarations
            .iter()
            .map(|declaration| Ok(text(&declaration.path)?))
            .collect::<Result<Vec<_>, Error>>()?;

        Ok(program.pin_mut().declare(&native::Environment {
            name,
            is_roblox: roblox.is_some(),
            roblox: roblox.map_or("", |roblox| &roblox.declarations),
            enumerations: roblox.map_or(&[], |roblox| &roblox.enumerations),

            classes: self.classes(),

            deprecations: roblox.map_or(&[], |roblox| &roblox.deprecations),
            restrictions: roblox.map_or(&[], |roblox| &roblox.restrictions),
            palette: roblox.map_or(&[], |roblox| &roblox.palette),

            declarations: self
                .declarations
                .iter()
                .zip(&paths)
                .map(|(declaration, path)| native::Library {
                    package: CUSTOM,
                    path,
                    text: &declaration.text,
                })
                .collect(),
        })?)
    }
}

/// Returns the classes that `game:GetService` provides to a file.
///
/// # Errors
/// A file, setting, or Roblox declaration is unavailable.
pub fn services(project: &Project, path: &Path, assets: &dyn Assets) -> Result<Vec<String>, Error> {
    if !project.is_roblox(path)? {
        return Ok(Vec::new());
    }

    let environment = Environment::read(project, &*project.settings(path)?, true, assets)?;

    Ok(environment
        .classes()
        .iter()
        .filter(|class| class.is_service)
        .map(|class| class.name.clone())
        .collect())
}
