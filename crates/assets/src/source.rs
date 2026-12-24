use instar_project::Security;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Namespace {
    Luau,
    Roblox,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Source {
    Profile(Security),
    Documentation(Namespace),
}

impl Source {
    pub(crate) const ALL: [Self; 6] = [
        Self::Profile(Security::None),
        Self::Profile(Security::Local),
        Self::Profile(Security::Plugin),
        Self::Profile(Security::Roblox),
        Self::Documentation(Namespace::Luau),
        Self::Documentation(Namespace::Roblox),
    ];

    pub(crate) fn path(self) -> &'static str {
        match self {
            Self::Profile(Security::None) => "roblox/none.json",
            Self::Profile(Security::Local) => "roblox/local.json",
            Self::Profile(Security::Plugin) => "roblox/plugin.json",
            Self::Profile(Security::Roblox) => "roblox/roblox.json",
            Self::Documentation(Namespace::Luau) => "luau/documentation.json",
            Self::Documentation(Namespace::Roblox) => "roblox/documentation.json",
        }
    }
}

pub(crate) fn level(security: Security) -> &'static str {
    match security {
        Security::None => "none",
        Security::Local => "local",
        Security::Plugin => "plugin",
        Security::Roblox => "roblox",
    }
}
