use std::collections::HashSet;

use instar_format::Options;
use instar_syntax::{File, is_name, quoted};

use super::{
    Error,
    annotations::optional,
    api::{Class, Kind, Member, Parameter, Privilege, Signature},
    blocks::{self, Block},
    corrections::Corrections,
};

pub(crate) struct Declarations<'text> {
    pub(crate) corrections: &'text Corrections,

    pub(crate) shared: String,

    pub(crate) injected: String,

    pub(crate) classes: &'text [Class],
    pub(crate) data_types: &'text [Class],
    pub(crate) libraries: &'text [Class],

    /// Members to add to what Roblox describes, or to use instead.
    pub(crate) extensions: Vec<Block>,
}

impl Declarations<'_> {
    pub(crate) fn write(&self, privilege: Privilege) -> Result<String, Error> {
        let mut output = self.shared.clone();

        for class in self.data_types {
            output += &self.class(class, privilege);
        }

        output += &self.injected;

        for class in self.classes {
            output += &self.class(class, privilege);
        }

        for library in self.libraries {
            output += &self.library(library);
        }

        let output = blocks::join(blocks::split("Generated types", &output)?)?;

        instar_format::format(&File::new(output), &Options::default())
            .map_err(|error| Error::input("Generated types", &error.message))
    }

    pub(crate) fn review(&self) {
        for Block { name, is_type, .. } in &self.extensions {
            let mut described = if *is_type {
                self.classes.iter().chain(self.data_types)
            } else {
                self.libraries.iter().chain(&[])
            };

            if !described.any(|class| class.name == *name) {
                tracing::warn!(name, "This declaration extends nothing.");
            }
        }
    }

    fn extension(&self, name: &str, is_type: bool) -> &[(String, String)] {
        self.extensions
            .iter()
            .find(|block| block.is_type == is_type && block.name == name)
            .map_or_default(|block| block.members.as_slice())
    }

    fn class(&self, class: &Class, privilege: Privilege) -> String {
        if self.corrections.exclusions.types.contains(&class.name) {
            return String::new();
        }

        let extends = class
            .superclass
            .as_ref()
            .map_or_default(|name| format!(" extends {name}"));

        let mut output = format!("declare extern type {}{extends} with\n", class.name);

        let replacements = self.extension(&class.name, true);
        let mut replaced = HashSet::new();

        let replace = |output: &mut String, name: &str, modifier: &str| {
            for (_, text) in replacements.iter().filter(|(known, _)| known == name) {
                *output += modifier;
                *output += text;
                *output += "\n";
            }
        };

        for member in &class.members {
            let is_replaced = replacements.iter().any(|(name, _)| *name == member.name);

            if is_replaced && !replaced.insert(member.name.as_str()) {
                continue;
            }

            let Some(modifier) = modifier(member, privilege) else {
                continue;
            };

            if is_replaced {
                replace(&mut output, &member.name, modifier);
            } else {
                output += modifier;
                output += &declaration(member);
                output += "\n";
            }
        }

        for (name, _) in replacements {
            if !replaced.insert(name)
                || self
                    .inherited(class, name)
                    .is_some_and(|member| !member.access.is_any(privilege))
            {
                continue;
            }

            let modifier = self
                .inherited(class, name)
                .and_then(|member| modifier(member, privilege))
                .unwrap_or_default();

            replace(&mut output, name, modifier);
        }

        output + "end\n\n"
    }

    fn inherited(&self, class: &Class, name: &str) -> Option<&Member> {
        let mut parent = class.superclass.as_ref();

        for _ in self.classes {
            let class = self
                .classes
                .iter()
                .find(|class| Some(&class.name) == parent)?;

            if let Some(member) = class.members.iter().find(|member| member.name == name) {
                return Some(member);
            }

            parent = class.superclass.as_ref();
        }

        None
    }

    fn library(&self, library: &Class) -> String {
        let replacements = self.extension(&library.name, false);

        let mut fields: Vec<_> = replacements.iter().map(|(_, text)| text.clone()).collect();

        let members: Vec<_> = library
            .members
            .iter()
            .filter(|member| !replacements.iter().any(|(name, _)| *name == member.name))
            .collect();

        fields.extend(
            members
                .iter()
                .filter(|member| matches!(member.kind, Kind::Property(_)))
                .map(|member| declaration(member)),
        );

        let mut finished = HashSet::new();

        for member in &members {
            if !matches!(member.kind, Kind::Function(_)) || !finished.insert(&member.name) {
                continue;
            }

            let overloads: Vec<_> = members
                .iter()
                .filter(|other| other.name == member.name)
                .filter_map(|other| match &other.kind {
                    Kind::Function(signature) => Some(function_type(signature)),
                    _ => None,
                })
                .collect();

            let annotation = if let [overload] = overloads.as_slice() {
                overload.clone()
            } else {
                format!("({})", overloads.join(") & ("))
            };

            fields.push(format!("{}: {annotation}", key(&member.name)));
        }

        format!(
            "declare {}: {{\n{}\n}}\n\n",
            library.name,
            fields.join(",\n")
        )
    }
}

pub(crate) fn global(member: &Member) -> String {
    let attribute = if member.is_deprecated {
        "@deprecated "
    } else {
        ""
    };

    match &member.kind {
        Kind::Function(signature) => format!(
            "{attribute}declare function {}({}): {}\n",
            member.name,
            parameters(&signature.parameters, true),
            returns(&signature.returns)
        ),

        _ => format!("{attribute}declare {}\n", declaration(member)),
    }
}

fn modifier(member: &Member, privilege: Privilege) -> Option<&'static str> {
    let is_limitable = matches!(member.kind, Kind::Property(_)) && is_name(&member.name);

    match (
        member.access.can_read(privilege),
        member.access.can_write(privilege),
    ) {
        (false, false) => None,
        (true, false) if is_limitable => Some("read "),
        (false, true) if is_limitable => Some("write "),
        _ => Some(""),
    }
}

fn declaration(member: &Member) -> String {
    let name = key(&member.name);

    match &member.kind {
        Kind::Property(annotation) => format!("{name}: {annotation}"),
        Kind::Callback(signature) => format!("{name}: {}", function_type(signature)),

        Kind::Function(signature) => {
            let separator = if signature.parameters.is_empty() {
                ""
            } else {
                ", "
            };

            format!(
                "function {name}(self{separator}{}): {}",
                parameters(&signature.parameters, true),
                returns(&signature.returns)
            )
        }

        Kind::Event(parameters) => {
            let arguments: Vec<_> = parameters
                .iter()
                .map(|parameter| parameter.annotation.clone())
                .collect();

            format!("{name}: RBXScriptSignal<{}>", returns(&arguments))
        }
    }
}

fn function_type(signature: &Signature) -> String {
    format!(
        "({}) -> {}",
        parameters(&signature.parameters, false),
        returns(&signature.returns)
    )
}

fn parameters(parameters: &[Parameter], is_declaration: bool) -> String {
    let parameters: Vec<_> = parameters
        .iter()
        .enumerate()
        .map(|(index, parameter)| {
            let is_last = index + 1 == parameters.len();
            let is_variadic = parameter.annotation.starts_with("...") || parameter.name == "...";

            if is_variadic && is_last {
                let colon = if is_declaration { ": " } else { "" };

                return format!("...{colon}{}", parameter.annotation.trim_start_matches('.'));
            }

            let name = if is_name(&parameter.name) && parameter.name != "self" {
                parameter.name.clone()
            } else {
                format!("argument{index}")
            };

            let annotation = if is_variadic {
                "any"
            } else {
                &parameter.annotation
            };

            let annotation = if parameter.has_default {
                &optional(annotation)
            } else {
                annotation
            };

            format!("{name}: {annotation}")
        })
        .collect();

    parameters.join(", ")
}

fn returns(annotations: &[String]) -> String {
    if let [annotation] = annotations {
        return annotation.clone();
    }

    let annotations: Vec<_> = annotations
        .iter()
        .enumerate()
        .map(|(index, annotation)| {
            if annotation.starts_with("...") && index + 1 < annotations.len() {
                "any"
            } else {
                annotation
            }
        })
        .collect();

    format!("({})", annotations.join(", "))
}

fn key(name: &str) -> String {
    if is_name(name) {
        name.to_owned()
    } else {
        format!("[{}]", quoted(name))
    }
}
