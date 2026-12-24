use std::collections::{BTreeMap, HashSet};

use instar_types::Builtin;

use super::{
    Error,
    api::{Access, Class, Kind, Member, Parameter, Signature},
    articles::Article,
    corrections::Corrections,
    dump::Dump,
};

pub(crate) struct Reference {
    pub(crate) data_types: Vec<Class>,

    pub(crate) libraries: Vec<Class>,

    pub(crate) globals: Vec<Member>,
}

pub(crate) struct Declared<'text> {
    pub(crate) types: HashSet<&'text str>,
    pub(crate) values: HashSet<&'text str>,

    pub(crate) injected: HashSet<&'text str>,

    pub(crate) extended: HashSet<&'text str>,
}

struct Reader<'text> {
    corrections: &'text Corrections,
    enumerations: HashSet<&'text str>,
}

impl Reference {
    pub(crate) fn new(
        articles: &BTreeMap<&str, Article>,
        dump: &Dump,
        corrections: &Corrections,
        builtins: &[Builtin],
        declared: &Declared<'_>,
    ) -> Result<Self, Error> {
        let reader = Reader {
            corrections,
            enumerations: dump
                .enumerations
                .iter()
                .map(|enumeration| enumeration.name.as_str())
                .collect(),
        };

        let is_builtin = |name: &str| {
            builtins
                .iter()
                .any(|builtin| !builtin.is_type && !builtin.is_member && builtin.name == name)
        };

        let mut reference = Self {
            data_types: Vec::new(),
            libraries: Vec::new(),
            globals: Vec::new(),
        };

        for (path, article) in articles {
            let name = article.name.as_str();
            let is_declared = declared.values.contains(name);

            match path.split_once('/').map(|(category, _)| category) {
                Some("datatypes") if !matches!(name, "Enum" | "EnumItem" | "Enums") => {
                    if !declared.types.contains(name)
                        && !dump.classes.iter().any(|class| class.name == name)
                    {
                        reference
                            .data_types
                            .push(reader.class(article, reader.members(article)?));
                    }

                    let members = reader.constructors(article)?;

                    if !is_declared && !members.is_empty() {
                        reference.libraries.push(reader.class(article, members));
                    }
                }

                Some("libraries")
                    if !is_declared
                        && !declared.injected.contains(name)
                        && (!is_builtin(name) || declared.extended.contains(name)) =>
                {
                    let members = reader.library(article, builtins)?;
                    reference.libraries.push(reader.class(article, members));
                }

                Some("globals") if *path == "globals/RobloxGlobals.yaml" => {
                    let is_new = |member: &&Article| {
                        let name = member.name.as_str();

                        !matches!(name, "Enum" | "shared")
                            && !corrections.exclusions.globals.contains(name)
                            && !declared.values.contains(name)
                            && !is_builtin(name)
                    };

                    for property in article.properties.iter().filter(is_new) {
                        reference.globals.push(reader.property(property)?);
                    }

                    for function in article.functions.iter().filter(is_new) {
                        reference.globals.push(reader.function(function, None)?);
                    }
                }

                _ => {}
            }
        }

        Ok(reference)
    }
}

impl Reader<'_> {
    fn class(&self, article: &Article, mut members: Vec<Member>) -> Class {
        for member in &mut members {
            self.corrections.apply(&article.name, member);
        }

        Class {
            name: article.name.clone(),
            superclass: None,
            members,
            is_service: false,
            is_creatable: false,
        }
    }

    fn members(&self, article: &Article) -> Result<Vec<Member>, Error> {
        let properties = article
            .properties
            .iter()
            .filter(|property| {
                !article
                    .constants
                    .iter()
                    .any(|constant| constant.name == property.name)
            })
            .map(|property| self.property(property));

        let methods = article
            .methods
            .iter()
            .map(|method| self.function(method, None));

        let operations = article.operations.iter().map(|operation| {
            let name = match (operation.operator.as_str(), &operation.operand) {
                ("+", _) => "__add",
                ("-", None) => "__unm",
                ("-", Some(_)) => "__sub",
                ("*", _) => "__mul",
                ("/", _) => "__div",
                ("//", _) => "__idiv",

                (operator, _) => {
                    return Err(Error::Mismatch(format!(
                        "`{}` has the unknown operator `{operator}`.",
                        article.name
                    )));
                }
            };

            let parameters = operation
                .operand
                .iter()
                .map(|operand| Parameter {
                    name: "other".to_owned(),
                    annotation: self.annotation(operand),
                    has_default: false,
                })
                .collect();

            Ok(Member {
                name: name.to_owned(),

                kind: Kind::Function(Signature {
                    parameters,
                    returns: vec![self.annotation(&operation.result)],
                }),

                access: Access::EVERYONE,
                is_deprecated: false,
            })
        });

        properties.chain(methods).chain(operations).collect()
    }

    fn constructors(&self, article: &Article) -> Result<Vec<Member>, Error> {
        let constructors = article
            .constructors
            .iter()
            .map(|constructor| self.function(constructor, Some(&article.name)));

        let constants = article
            .constants
            .iter()
            .map(|constant| self.property(constant));

        let functions = article
            .functions
            .iter()
            .map(|function| self.function(function, None));

        constructors.chain(constants).chain(functions).collect()
    }

    fn library(&self, article: &Article, builtins: &[Builtin]) -> Result<Vec<Member>, Error> {
        let is_included =
            |member: &&Article| !self.corrections.exclusions.globals.contains(&member.name);

        let mut members = article
            .properties
            .iter()
            .filter(is_included)
            .map(|property| self.property(property))
            .chain(
                article
                    .functions
                    .iter()
                    .filter(is_included)
                    .map(|function| self.function(function, None)),
            )
            .collect::<Result<Vec<_>, _>>()?;

        for builtin in builtins
            .iter()
            .filter(|builtin| !builtin.is_type && builtin.is_member)
        {
            if let Some((owner, name)) = builtin.name.split_once('.')
                && owner == article.name
                && !members.iter().any(|member| member.name == name)
            {
                members.push(Member {
                    name: name.to_owned(),
                    kind: Kind::Property(format!("typeof({})", builtin.name)),
                    access: Access::EVERYONE,
                    is_deprecated: false,
                });
            }
        }

        Ok(members)
    }

    fn property(&self, article: &Article) -> Result<Member, Error> {
        Ok(Self::member(
            article,
            Kind::Property(self.required(article)?),
        ))
    }

    fn function(&self, article: &Article, constructed: Option<&str>) -> Result<Member, Error> {
        let missing = |part| {
            Error::Mismatch(format!(
                "The reference page of `{}` has no {part}.",
                article.name
            ))
        };

        let parameters = article
            .parameters
            .as_ref()
            .ok_or_else(|| missing("parameters"))?
            .iter()
            .map(|parameter| {
                Ok(Parameter {
                    name: parameter.name.clone(),
                    annotation: self.required(parameter)?,
                    has_default: parameter.default.is_some(),
                })
            })
            .collect::<Result<_, Error>>()?;

        let returns = match (&article.returns, constructed) {
            (Some(returns), _) => returns
                .iter()
                .filter(|value| value.annotation.as_deref() != Some("()"))
                .map(|value| self.required(value))
                .collect::<Result<_, _>>()?,

            (None, Some(name)) => vec![name.to_owned()],
            (None, None) => return Err(missing("returns")),
        };

        Ok(Self::member(
            article,
            Kind::Function(Signature {
                parameters,
                returns,
            }),
        ))
    }

    fn member(article: &Article, kind: Kind) -> Member {
        let has_tag = |name: &str| article.tags.iter().any(|tag| tag == name);

        let access = if has_tag("NotScriptable") {
            Access {
                read: None,
                write: None,
            }
        } else {
            Access {
                read: Access::EVERYONE.read.filter(|_| !has_tag("WriteOnly")),
                write: Access::EVERYONE.write.filter(|_| !has_tag("ReadOnly")),
            }
        };

        Member {
            name: article.member_name().to_owned(),
            kind,
            access,
            is_deprecated: has_tag("Deprecated"),
        }
    }

    fn required(&self, article: &Article) -> Result<String, Error> {
        article
            .annotation
            .as_deref()
            .map(|annotation| self.annotation(annotation))
            .ok_or_else(|| {
                Error::Mismatch(format!(
                    "The reference page of `{}` has no type.",
                    article.name
                ))
            })
    }

    fn annotation(&self, name: &str) -> String {
        let name = name.trim();

        let argument = |generic| {
            name.strip_prefix(generic)
                .and_then(|rest| rest.strip_suffix('>'))
        };

        if let Some(element) = argument("Array<") {
            format!("{{ {} }}", self.annotation(element))
        } else if let Some(element) = argument("Tuple<") {
            format!("...{}", self.annotation(element))
        } else if name.contains('|') {
            let options: Vec<_> = name
                .split('|')
                .map(|option| self.annotation(option))
                .collect();

            options.join(" | ")
        } else if let Some(inner) = name.strip_suffix('?') {
            format!("{}?", self.annotation(inner))
        } else if self.enumerations.contains(name) {
            format!("Enum.{name}")
        } else {
            self.corrections.annotation(name)
        }
    }
}
