pub(crate) struct Class {
    pub(crate) name: String,
    pub(crate) superclass: Option<String>,
    pub(crate) members: Vec<Member>,
    pub(crate) is_service: bool,
    pub(crate) is_creatable: bool,
}

pub(crate) struct Member {
    pub(crate) name: String,
    pub(crate) kind: Kind,
    pub(crate) access: Access,
    pub(crate) is_deprecated: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum Kind {
    Property(String),
    Function(Signature),
    Callback(Signature),
    Event(Vec<Parameter>),
}

#[derive(Clone, Debug)]
pub(crate) struct Signature {
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) returns: Vec<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct Parameter {
    pub(crate) name: String,
    pub(crate) annotation: String,
    pub(crate) has_default: bool,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Privilege {
    None,
    LocalUser,
    Plugin,
    WritePlayer,
    RobloxScript,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Access {
    pub(crate) read: Option<Privilege>,
    pub(crate) write: Option<Privilege>,
}

impl Access {
    pub(crate) const EVERYONE: Self = Self {
        read: Some(Privilege::None),
        write: Some(Privilege::None),
    };

    pub(crate) fn tagged(self, has_tag: impl Fn(&str) -> bool) -> Self {
        let is_hidden = has_tag("NotScriptable");

        Self {
            read: self.read.filter(|_| !is_hidden && !has_tag("WriteOnly")),
            write: self.write.filter(|_| !is_hidden && !has_tag("ReadOnly")),
        }
    }

    pub(crate) fn can_read(self, privilege: Privilege) -> bool {
        self.read.is_some_and(|least| least <= privilege)
    }

    pub(crate) fn can_write(self, privilege: Privilege) -> bool {
        self.write.is_some_and(|least| least <= privilege)
    }

    pub(crate) fn is_any(self, privilege: Privilege) -> bool {
        self.can_read(privilege) || self.can_write(privilege)
    }
}
