use crate::instances::{Context, Instance, Location};

/// Side of a running game that code runs on.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Runtime {
    /// Either side, or neither, such as in plugins.
    Shared,

    /// Clients of players.
    Client,

    /// Server.
    Server,
}

impl Runtime {
    /// Returns where a script or module runs.
    #[must_use]
    pub fn of(location: &Location) -> Self {
        let instance = location.get();
        let instances = location.tree.instances();

        match instance.class.as_str() {
            "LocalScript" => return Self::Client,

            "Script" => {
                return match instance.context.or_else(|| named(instance)) {
                    Some(Context::Client) => Self::Client,
                    Some(Context::Server) => Self::Server,
                    None if instances[0].class == "DataModel" => Self::Server,
                    Some(Context::Plugin) | None => Self::Shared,
                };
            }

            _ => {}
        }

        location
            .tree
            .ancestors(location.instance)
            .find_map(|ancestor| match instances[ancestor].class.as_str() {
                "ServerScriptService" | "ServerStorage" => Some(Self::Server),

                "StarterPlayer"
                | "StarterPlayerScripts"
                | "StarterCharacterScripts"
                | "StarterGui"
                | "StarterPack"
                | "ReplicatedFirst" => Some(Self::Client),

                _ => None,
            })
            .unwrap_or(Self::Shared)
    }

    pub(crate) fn reaches(self, target: Self) -> bool {
        self == Self::Shared || target == Self::Shared || self == target
    }
}

/// Returns where the file name of a script says that it runs, which is all that sourcemaps have.
fn named(instance: &Instance) -> Option<Context> {
    let stem = instance.source.as_ref()?.file_stem()?.to_str()?;

    match stem.rsplit_once('.')?.1 {
        "client" => Some(Context::Client),
        "plugin" => Some(Context::Plugin),
        _ => None,
    }
}
