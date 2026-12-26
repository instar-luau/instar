use serde::Deserialize;
use serde_json::Value;

use super::{
    Error,
    annotations::optional,
    api::{Access, Class, Kind, Member, Parameter, Privilege, Signature},
    corrections::Corrections,
};

pub(crate) struct Dump {
    pub(crate) classes: Vec<Class>,
    pub(crate) enumerations: Vec<Enumeration>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawDump {
    classes: Vec<RawClass>,

    #[serde(rename = "Enums")]
    enumerations: Vec<Enumeration>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Enumeration {
    pub(crate) name: String,
    pub(crate) items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Item {
    pub(crate) name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawClass {
    name: String,
    superclass: String,
    members: Vec<RawMember>,

    #[serde(default)]
    tags: Tags,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawMember {
    name: String,
    security: Security,

    #[serde(default)]
    tags: Tags,

    #[serde(flatten)]
    kind: RawKind,
}

#[derive(Deserialize)]
#[serde(tag = "MemberType")]
enum RawKind {
    #[serde(rename_all = "PascalCase")]
    Property { value_type: RawType },

    #[serde(rename_all = "PascalCase")]
    Function {
        parameters: Vec<RawParameter>,
        return_type: Returns,
    },

    #[serde(rename_all = "PascalCase")]
    Callback {
        parameters: Vec<RawParameter>,
        return_type: Returns,
    },

    #[serde(rename_all = "PascalCase")]
    Event { parameters: Vec<RawParameter> },
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawParameter {
    name: String,
    r#type: RawType,
    default: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawType {
    category: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Returns {
    One(RawType),
    Many(Vec<RawType>),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Security {
    Both(String),

    #[serde(rename_all = "PascalCase")]
    Separate {
        read: String,
        write: String,
    },
}

#[derive(Default, Deserialize)]
struct Tags(Vec<Value>);

impl Tags {
    fn contains(&self, name: &str) -> bool {
        self.0.iter().any(|tag| tag == name)
    }
}

impl Dump {
    pub(crate) fn new(text: &str, corrections: &Corrections) -> Result<Self, Error> {
        let raw: RawDump =
            serde_json::from_str(text).map_err(|error| Error::input("API dump", &error))?;

        let classes = raw
            .classes
            .into_iter()
            .map(|class| Class {
                members: class
                    .members
                    .into_iter()
                    .map(|member| member.convert(corrections))
                    .collect(),

                superclass: Some(class.superclass).filter(|name| name != "<<<ROOT>>>"),
                is_service: class.tags.contains("Service"),

                is_creatable: !class.tags.contains("Service")
                    && !class.tags.contains("NotCreatable"),

                name: class.name,
            })
            .collect();

        Ok(Self {
            classes,
            enumerations: raw.enumerations,
        })
    }
}

impl RawMember {
    fn convert(self, corrections: &Corrections) -> Member {
        let access = if self.tags.contains("NotScriptable") {
            Access {
                read: None,
                write: None,
            }
        } else {
            let (read, write) = match &self.security {
                Security::Both(name) => (privilege(name), privilege(name)),
                Security::Separate { read, write } => (privilege(read), privilege(write)),
            };

            Access {
                read: read.filter(|_| !self.tags.contains("WriteOnly")),
                write: write.filter(|_| !self.tags.contains("ReadOnly")),
            }
        };

        let kind = match self.kind {
            RawKind::Property { value_type } => {
                let annotation = value_type.convert(corrections);
                let can_be_unset = value_type.category == "Class" && access.write.is_some();

                Kind::Property(if can_be_unset {
                    optional(&annotation)
                } else {
                    annotation
                })
            }

            RawKind::Function {
                parameters,
                return_type,
            } => Kind::Function(signature(parameters, return_type, corrections)),

            RawKind::Callback {
                parameters,
                return_type,
            } => Kind::Callback(signature(parameters, return_type, corrections)),

            RawKind::Event {
                parameters: arguments,
            } => Kind::Event(parameters(arguments, corrections)),
        };

        Member {
            is_deprecated: self.tags.contains("Deprecated"),
            name: self.name,
            kind,
            access,
        }
    }
}

impl RawType {
    fn convert(&self, corrections: &Corrections) -> String {
        let (name, suffix) = self
            .name
            .strip_suffix('?')
            .map_or((self.name.as_str(), ""), |name| (name, "?"));

        let annotation = if self.category == "Enum" {
            format!("Enum.{name}")
        } else {
            corrections.annotation(name)
        };

        annotation + suffix
    }
}

fn signature(
    arguments: Vec<RawParameter>,
    returns: Returns,
    corrections: &Corrections,
) -> Signature {
    let returns = match returns {
        Returns::One(value) => vec![value],
        Returns::Many(values) => values,
    };

    Signature {
        parameters: parameters(arguments, corrections),

        returns: returns
            .iter()
            .filter(|value| !matches!(value.name.as_str(), "null" | "void"))
            .map(|value| value.convert(corrections))
            .collect(),
    }
}

fn parameters(parameters: Vec<RawParameter>, corrections: &Corrections) -> Vec<Parameter> {
    parameters
        .into_iter()
        .map(|parameter| Parameter {
            annotation: parameter.r#type.convert(corrections),
            name: parameter.name,
            has_default: parameter.default.is_some(),
        })
        .collect()
}

fn privilege(name: &str) -> Option<Privilege> {
    match name {
        "None" => Some(Privilege::None),
        "LocalUserSecurity" => Some(Privilege::LocalUser),
        "PluginSecurity" => Some(Privilege::Plugin),
        "WritePlayerSecurity" => Some(Privilege::WritePlayer),
        "RobloxScriptSecurity" => Some(Privilege::RobloxScript),
        _ => None,
    }
}
