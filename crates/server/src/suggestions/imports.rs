use std::{collections::BTreeMap, ops::Range, path::Path};

use instar_core::{
    analysis::{self, is_identifier},
    format::Insertion,
    lint::Symbols,
    settings::imports::Kind,
    workspace::{ImportStyle, Purpose},
};

use instar_bridge::{ExportKind, Frontend};
use serde::{Deserialize, Serialize};

use tower_lsp_server::{
    gen_lsp_types::{
        CompletionItem, CompletionItemKind, CompletionItemLabelDetails, InsertTextFormat, Position,
        TextEdit,
    },
    jsonrpc::{Error, Result},
};

use crate::{configuration::Require, document::Document, error::failure, project::Project};

use super::completion::{can_resolve, text_edit, word};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Import {
    Module(String),
    Service(String),
    Member { module: String, name: String },
    Type { module: String, name: String },
}

pub(super) struct ImportContext<'source> {
    pub(super) document: &'source Document,
    pub(super) position: Position,
    pub(super) symbols: &'source Symbols,
    pub(super) insertion: Insertion<'source>,
    pub(super) is_resolved: bool,
    pub(super) imports: BTreeMap<String, Option<String>>,
}

impl Import {
    pub(super) fn name(&self) -> Option<&str> {
        let name = match self {
            Self::Module(target) => {
                let path = Path::new(target);

                path.file_stem()
                    .and_then(|name| name.to_str())
                    .filter(|name| *name != "init")
                    .or_else(|| {
                        path.parent()
                            .and_then(Path::file_name)
                            .and_then(|name| name.to_str())
                    })
            }

            Self::Service(name) | Self::Member { name, .. } | Self::Type { name, .. } => {
                Some(name.as_str())
            }
        };

        name.filter(|name| is_identifier(name))
    }
}

fn resolve(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    module: &str,
    target: &Import,
    context: &ImportContext<'_>,
    should_defer: bool,
) -> Result<Option<(String, bool)>> {
    let insertion = &context.insertion;
    let imports = &context.imports;
    let symbols = context.symbols;

    let Some(name) = target.name() else {
        return Ok(None);
    };

    let is_type = matches!(target, Import::Type { .. });

    if !project.configuration.imports.is_enabled
        || if is_type {
            symbols.types.contains(name) || insertion.is_type_bound(name)
        } else {
            symbols.globals.contains(name) || insertion.is_bound(name)
        }
    {
        return Ok(None);
    }

    let binding = match target {
        Import::Member { module, .. } | Import::Type { module, .. } => {
            imports.get(module).and_then(Option::as_deref)
        }

        Import::Module(_) | Import::Service(_) => None,
    };

    let destination = match target {
        Import::Module(module) => Some((module, Kind::Module)),
        Import::Member { module, .. } => Some((module, Kind::Member)),
        Import::Type { module, .. } => Some((module, Kind::Type)),
        Import::Service(_) => None,
    };

    let expression = if let Some((target, kind)) = destination {
        if target == module
            || !project
                .workspace
                .imports(target)
                .map_err(failure)?
                .can_import(Path::new(target), kind, name)
            || project
                .workspace
                .is_excluded(target, Purpose::Index)
                .map_err(failure)?
            || binding.is_none() && insertion.is_bound("require")
        {
            return Ok(None);
        }

        if let Some(binding) = binding {
            binding.to_owned()
        } else {
            let is_instance = project.configuration.imports.require == Require::Instance;

            let style = if is_instance {
                ImportStyle::Instance
            } else {
                ImportStyle::String
            };

            let key = (module.to_owned(), target.clone(), is_instance);

            let expression =
                if should_defer && let Some(expression) = project.discovery.imports.get(&key) {
                    expression.clone()
                } else {
                    let expression = if project
                        .workspace
                        .can_import(module, target)
                        .map_err(failure)?
                    {
                        project
                            .workspace
                            .import(frontend, module, target, style)
                            .map_err(failure)?
                    } else {
                        None
                    };

                    if should_defer
                        && project
                            .has_capability("/workspace/didChangeWatchedFiles/dynamicRegistration")
                    {
                        project.discovery.imports.insert(key, expression.clone());
                    }

                    expression
                };

            let Some(expression) = expression else {
                return Ok(None);
            };

            expression
        }
    } else {
        if !symbols.globals.contains("game") {
            return Ok(None);
        }

        format!("game:GetService(\"{name}\")")
    };

    let root = expression.split(['.', ':', '[']).next().unwrap_or_default();

    if binding.is_none()
        && !expression.starts_with(['\'', '"'])
        && ((!is_type && root == name) || insertion.is_bound(root))
    {
        return Ok(None);
    }

    let expression = match target {
        Import::Module(_) | Import::Member { .. } | Import::Type { .. } if binding.is_none() => {
            format!("require({expression})")
        }

        Import::Member { .. } | Import::Type { .. } | Import::Module(_) | Import::Service(_) => {
            expression
        }
    };

    Ok(Some((expression, binding.is_some())))
}

fn declaration(
    project: &Project,
    target: &Import,
    context: &ImportContext<'_>,
    name: &str,
    expression: &str,
    is_bound: bool,
) -> Option<(String, String)> {
    let insertion = &context.insertion;
    let symbols = context.symbols;

    let value = if matches!(target, Import::Member { .. } | Import::Type { .. }) {
        format!("{expression}.{name}")
    } else {
        expression.to_owned()
    };

    let keyword = project.configuration.imports.binding.keyword();

    let (declaration_keyword, parameters, arguments) = if let Import::Type { module, name } = target
    {
        let alias = project
            .discovery
            .exports(module)
            .and_then(|exports| exports.types.iter().find(|alias| alias.name == *name))?;

        ("type", alias.parameters.as_str(), alias.arguments.as_str())
    } else {
        (keyword, "", "")
    };

    let declaration = match target {
        Import::Member { module, name } | Import::Type { module, name } if !is_bound => {
            let base = Import::Module(module.clone())
                .name()
                .unwrap_or("Module")
                .to_owned();

            let mut binding = base.clone();
            let mut suffix = 2;

            while binding == *name
                || symbols.globals.contains(&binding)
                || insertion.is_used(&binding)
            {
                binding = format!("{base}{suffix}");
                suffix += 1;
            }

            format!(
                "{keyword} {binding} = {expression}\n{declaration_keyword} {name}{parameters} = {binding}.{name}{arguments}"
            )
        }

        Import::Member { .. } | Import::Type { .. } | Import::Module(_) | Import::Service(_) => {
            format!("{declaration_keyword} {name}{parameters} = {value}{arguments}")
        }
    };

    Some((declaration, value))
}

pub(super) fn imported(
    project: &mut Project,
    frontend: &mut Frontend<'_>,
    module: &str,
    target: &Import,
    quality: u8,
    context: &ImportContext<'_>,
) -> Result<Option<CompletionItem>> {
    let document = context.document;
    let position = context.position;
    let insertion = &context.insertion;

    let Some(name) = target.name() else {
        return Ok(None);
    };

    let offset = document.offset(position, project.encoding)?;
    let replacement = word(&document.text, offset);
    let is_combined = insertion.end() == replacement.start;

    let should_defer =
        !context.is_resolved && !is_combined && can_resolve(project, "additionalTextEdits");

    let Some((expression, is_bound)) =
        resolve(project, frontend, module, target, context, should_defer)?
    else {
        return Ok(None);
    };

    let Some((declaration, value)) =
        declaration(project, target, context, name, &expression, is_bound)
    else {
        return Ok(None);
    };

    if insertion.range.end > replacement.start || analysis::validate(&declaration).is_err() {
        return Ok(None);
    }

    let mut import_edit = None;

    if !should_defer {
        let settings = project.workspace.formatting(module).map_err(failure)?;
        let edit = insertion.format(&declaration, &settings).map_err(failure)?;
        let mut proposed = document.text.to_string();
        proposed.replace_range(replacement.clone(), name);
        proposed.replace_range(edit.range.clone(), &edit.replacement);

        if analysis::validate(&proposed).is_err() && analysis::validate(&document.text).is_ok() {
            return Ok(None);
        }

        import_edit = Some(edit);
    }

    let is_merged = import_edit
        .as_ref()
        .is_some_and(|edit| edit.range.start == replacement.start);

    let replacement = document.range(replacement, project.encoding)?;

    Ok(Some(CompletionItem {
        label: name.to_owned(),
        label_details: if let Import::Member { module, .. }
        | Import::Type { module, .. }
        | Import::Module(module) = target
        {
            Some(CompletionItemLabelDetails {
                description: Some(
                    Path::new(module)
                        .strip_prefix(project.workspace.directory())
                        .unwrap_or_else(|_| Path::new(module))
                        .display()
                        .to_string(),
                ),
                ..CompletionItemLabelDetails::default()
            })
        } else {
            None
        },
        kind: Some(match target {
            Import::Module(_) => CompletionItemKind::Module,
            Import::Service(_) => CompletionItemKind::Variable,
            Import::Type { .. } => CompletionItemKind::TypeParameter,

            Import::Member { module, name } => {
                let member = project
                    .discovery
                    .exports(module)
                    .ok_or_else(Error::content_modified)?
                    .members
                    .iter()
                    .find(|member| member.name == *name)
                    .ok_or_else(Error::content_modified)?;

                if member.kind == ExportKind::Function {
                    CompletionItemKind::Function
                } else if member.kind == ExportKind::Unresolved {
                    CompletionItemKind::Field
                } else {
                    CompletionItemKind::Variable
                }
            }
        }),
        detail: Some(value),
        text_edit: Some(text_edit(
            project,
            replacement,
            position,
            if let Some(edit) = &import_edit
                && is_merged
            {
                format!("{}{name}", edit.replacement)
            } else {
                name.to_owned()
            },
        )),
        insert_text_format: Some(InsertTextFormat::PlainText),
        additional_text_edits: if is_merged {
            None
        } else {
            import_edit
                .map(|edit| -> Result<_> {
                    Ok(vec![TextEdit {
                        range: document.range(edit.range, project.encoding)?,
                        new_text: edit.replacement,
                    }])
                })
                .transpose()?
        },
        sort_text: Some(ranking(project, module, target, quality, context)?),
        ..CompletionItem::default()
    }))
}

fn ranking(
    project: &Project,
    source: &str,
    target: &Import,
    quality: u8,
    context: &ImportContext<'_>,
) -> Result<String> {
    let name = target.name().unwrap_or_default();

    let (priority, distance, route) = match target {
        Import::Service(name) => (1, 0, name.as_str()),

        Import::Module(module) | Import::Member { module, .. } | Import::Type { module, .. } => {
            let imported = matches!(target, Import::Member { .. } | Import::Type { .. })
                && context.imports.get(module).is_some_and(Option::is_some);

            let dependency = project
                .workspace
                .imports(module)
                .map_err(failure)?
                .dependency_root(Path::new(module))
                .is_some();

            let priority = if imported {
                0
            } else if matches!(target, Import::Member { .. } | Import::Type { .. }) {
                4
            } else if dependency {
                3
            } else {
                2
            };

            let source = Path::new(source)
                .parent()
                .unwrap_or_else(|| Path::new(source));

            let target = Path::new(module)
                .parent()
                .unwrap_or_else(|| Path::new(module));

            let common = source
                .components()
                .zip(target.components())
                .take_while(|(left, right)| left == right)
                .count();

            let distance = source.components().count() + target.components().count() - 2 * common;

            (priority, distance, module.as_str())
        }
    };

    Ok(format!("~{priority}{quality}{distance:08}:{name}:{route}"))
}

pub(super) fn module_imports(
    module: &str,
    document: &Document,
    imports: &[instar_bridge::Import],
) -> Result<BTreeMap<String, Vec<Range<usize>>>> {
    let mut modules: BTreeMap<_, Vec<_>> = BTreeMap::new();

    for import in imports
        .iter()
        .filter(|import| import.location.module == module)
    {
        let ranges = modules.entry(import.target.clone()).or_default();

        if !imports
            .iter()
            .any(|other| other.location == import.location && other.target != import.target)
        {
            ranges.push(document.native_bytes(import.location.range)?);
        }
    }

    Ok(modules)
}

pub(super) fn module_bindings(
    imports: BTreeMap<String, Vec<Range<usize>>>,
    insertion: &Insertion<'_>,
) -> BTreeMap<String, Option<String>> {
    imports
        .into_iter()
        .map(|(module, ranges)| {
            (
                module,
                ranges.iter().find_map(|range| insertion.binding(range)),
            )
        })
        .collect()
}
