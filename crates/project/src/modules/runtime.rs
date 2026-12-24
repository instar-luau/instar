use crate::instances::Location;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Runtime {
    Shared,
    Client,
    Server,
}

impl Runtime {
    pub(crate) fn of(location: &Location) -> Self {
        let instance = location.get();

        match instance.class.as_str() {
            "LocalScript" => return Self::Client,

            "Script" => {
                let is_client = instance
                    .source
                    .as_ref()
                    .and_then(|path| path.file_stem()?.to_str())
                    .is_some_and(|stem| stem.ends_with(".client"));

                return if is_client {
                    Self::Client
                } else {
                    Self::Server
                };
            }

            _ => {}
        }

        let instances = location.tree.instances();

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
