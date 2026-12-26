use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use gen_lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemLabelDetails, CompletionItemTextEdit,
    InsertTextFormat, TextEdit,
};

use instar_assets::Names;
use instar_format::{Insertion, Options};
use instar_project::{Binding, Importable, Module, Purpose, Require, Routes, Style};
use instar_syntax::{Access, Edit, Export, Exports, File, Space, Target, is_name, quoted};
use instar_types::services;
use rayon::iter::{IntoParallelRefIterator as _, ParallelIterator as _};
use serde::{Deserialize, Serialize};

use super::{
    Error, Result, Snapshot,
    completion::{Place, is_deferred},
    matching::{Match, matching},
    settings,
};

const LIMIT: usize = 100;
const DEPTH: usize = 8;

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Import {
    Service(String),
    Module(PathBuf),
    Member(PathBuf, String),
    Type(PathBuf, String),
}

impl Import {
    fn name(&self) -> &str {
        match self {
            Self::Module(path) => name(path).unwrap_or_default(),
            Self::Service(name) | Self::Member(_, name) | Self::Type(_, name) => name,
        }
    }

    fn module(&self) -> Option<&Path> {
        match self {
            Self::Service(_) => None,
            Self::Module(path) | Self::Member(path, _) | Self::Type(path, _) => Some(path),
        }
    }

    fn space(&self) -> Space {
        if matches!(self, Self::Type(..)) {
            Space::Type
        } else {
            Space::Value
        }
    }
}

struct Candidate {
    rank: (Match, u8, usize),
    import: Import,
    is_function: bool,
}

struct Origin {
    expression: String,
    is_bound: bool,
}

pub(crate) struct Repair {
    pub(crate) title: String,
    pub(crate) edits: Vec<Edit>,
    rank: (Match, u8, usize),
}

pub(crate) struct Missing {
    pub(crate) range: Range<usize>,
    space: Space,
}

pub(crate) struct Imports<'file> {
    place: &'file Place<'file>,
    insertion: Insertion<'file>,
    names: Arc<Names>,
    routes: Routes<'file>,
    style: Style,
    imported: HashMap<PathBuf, Option<&'file str>>,
}

impl<'file> Imports<'file> {
    pub(crate) fn new(place: &'file Place<'file>, options: &'file Options) -> Result<Option<Self>> {
        let Snapshot {
            project, library, ..
        } = place.snapshot;

        let Some(insertion) = Insertion::new(place.file, options, place.word.start) else {
            return Ok(None);
        };

        Ok(Some(Self {
            imported: imported(place, &insertion)?,
            names: library.names(project, place.path)?,
            routes: project.routes(place.path)?,
            style: project.style(place.path)?,
            place,
            insertion,
        }))
    }

    fn matches(&self, is_type: bool) -> Result<Vec<Candidate>> {
        let snapshot = self.place.snapshot;
        let importable = snapshot.project.importable()?;

        let mut candidates: Vec<_> = importable
            .par_iter()
            .map(|module| self.candidates(module, is_type))
            .flatten_iter()
            .collect();

        if !is_type {
            candidates.extend(
                services(&snapshot.project, self.place.path, &snapshot.library)?
                    .into_iter()
                    .filter_map(|name| self.candidate(Import::Service(name), 1, 0, false)),
            );
        }

        candidates.sort_unstable_by(|left, right| {
            left.rank
                .cmp(&right.rank)
                .then_with(|| left.import.name().cmp(right.import.name()))
                .then_with(|| left.import.cmp(&right.import))
        });

        Ok(candidates)
    }

    pub(crate) fn complete(
        &self,
        is_type: bool,
        known: &HashSet<&str>,
    ) -> Result<Vec<CompletionItem>> {
        let snapshot = self.place.snapshot;
        let mut candidates = self.matches(is_type)?;
        candidates.retain(|candidate| !known.contains(candidate.import.name()));

        let mut items = Vec::new();

        for candidate in candidates {
            snapshot.proceed()?;

            if let Some(item) = self.item(&candidate, items.len())? {
                items.push(item);
            }

            if items.len() == LIMIT {
                break;
            }
        }

        Ok(items)
    }

    pub(crate) fn resolve(&self, import: &Import, item: &mut CompletionItem) -> Result<()> {
        if !self.is_lazy() {
            return Ok(());
        }

        let Some(origin) = self.origin(import)? else {
            return Err(Error::Refused(format!(
                "`{}` can no longer be imported.",
                import.name()
            )));
        };

        item.additional_text_edits = Some(self.edits(import, &origin)?);

        Ok(())
    }

    fn is_lazy(&self) -> bool {
        let is_adjacent = self.insertion.end() == self.place.word.start;

        !is_adjacent && is_deferred(&self.place.snapshot.client, "additionalTextEdits")
    }

    fn candidates(&self, module: &Importable, is_type: bool) -> Vec<Candidate> {
        let path = &module.path;
        let binding = self.imported.get(path);
        let project = &self.place.snapshot.project;

        let is_private = module
            .boundary
            .as_ref()
            .is_some_and(|boundary| !self.place.path.starts_with(boundary));

        if path == self.place.path || is_private && binding.is_none() {
            return Vec::new();
        }

        let distance = distance(self.place.path, path);
        let mut found = Vec::new();

        if !is_type && !is_private && name(path).is_some() {
            let priority = if module.is_dependency { 3 } else { 2 };

            let import = Import::Module(path.clone());

            found.extend(self.candidate(import, priority, distance, false));
        }

        if self.place.snapshot.settings.imports == settings::Imports::Modules {
            return found;
        }

        let priority = if binding.is_some_and(Option::is_some) {
            0
        } else {
            4
        };

        let add = |import: Import, is_function: bool| {
            self.candidate(import, priority, distance, is_function)
        };

        if is_type {
            if let Ok(exports) = project.exports(path) {
                found.extend(exports.types.iter().filter_map(|exported| {
                    add(Import::Type(path.clone(), exported.name.clone()), false)
                }));
            }
        } else {
            found.extend(
                members(self.place.snapshot, path, binding.is_some(), DEPTH)
                    .into_iter()
                    .filter_map(|member| {
                        let is_function = member.is_function;

                        add(Import::Member(path.clone(), member.name), is_function)
                    }),
            );
        }

        found
    }

    fn candidate(
        &self,
        import: Import,
        priority: u8,
        distance: usize,
        is_function: bool,
    ) -> Option<Candidate> {
        let quality = matching(import.name(), self.place.prefix())?;

        self.is_free(&import).then_some(Candidate {
            rank: (quality, priority, distance),
            import,
            is_function,
        })
    }

    fn is_free(&self, import: &Import) -> bool {
        let name = import.name();
        let space = import.space();

        let is_known = if space == Space::Type {
            self.names.symbols.has_type(name.as_bytes())
        } else {
            self.names.symbols.has_value(name.as_bytes())
        };

        is_name(name) && !is_known && !self.insertion.is_taken(space, name)
    }

    fn origin(&self, import: &Import) -> Result<Option<Origin>> {
        let snapshot = self.place.snapshot;
        let is_taken = |name: &str| self.insertion.is_taken(Space::Value, name);

        let Some(path) = import.module() else {
            let is_available = self.names.symbols.has_value(b"game") && !is_taken("game");

            return Ok(is_available.then(|| Origin {
                expression: format!("game:GetService({})", quoted(import.name())),
                is_bound: false,
            }));
        };

        if !snapshot.project.is_selected(path, Purpose::Import)? {
            return Ok(None);
        }

        if !matches!(import, Import::Module(_))
            && let Some(Some(binding)) = self.imported.get(path)
        {
            return Ok(Some(Origin {
                expression: (*binding).to_owned(),
                is_bound: true,
            }));
        }

        if is_taken("require") || !self.routes.is_reachable(path) {
            return Ok(None);
        }

        let route = match self.style.require {
            Require::String => self.routes.path(path)?.map(|path| quoted(&path)),

            Require::Instance => {
                self.routes
                    .expression(path, &snapshot.library)
                    .filter(|expression| {
                        let root = expression
                            .split(['.', ':'])
                            .next()
                            .unwrap_or(expression.as_str());

                        !is_taken(root)
                            && (matches!(import, Import::Type(..)) || root != import.name())
                    })
            }
        };

        Ok(route.map(|route| Origin {
            expression: format!("require({route})"),
            is_bound: false,
        }))
    }

    fn declaration(&self, import: &Import, origin: &Origin) -> Result<String> {
        let expression = &origin.expression;
        let name = import.name();

        let keyword = match self.style.binding {
            Binding::Local => "local",
            Binding::Const => "const",
        };

        let (path, start, end) = match import {
            Import::Service(_) | Import::Module(_) => {
                return Ok(format!("{keyword} {name} = {expression}"));
            }

            Import::Member(path, _) => (path, format!("{keyword} {name}"), String::new()),

            Import::Type(path, _) => {
                let exports = self.place.snapshot.project.exports(path)?;

                let generics = exports
                    .types
                    .iter()
                    .find(|exported| exported.name == *name)
                    .map_or_default(|exported| {
                        (exported.parameters.clone(), exported.arguments.clone())
                    });

                (path, format!("type {name}{}", generics.0), generics.1)
            }
        };

        if origin.is_bound {
            return Ok(format!("{start} = {expression}.{name}{end}"));
        }

        let binding = self.binding(path, name);

        Ok(format!(
            "{keyword} {binding} = {expression}\n{start} = {binding}.{name}{end}"
        ))
    }

    fn binding(&self, path: &Path, member: &str) -> String {
        let base = name(path).unwrap_or("Module");

        let is_free = |name: &str| {
            name != member
                && !self.names.symbols.has_value(name.as_bytes())
                && !self.insertion.is_used(name)
        };

        let mut binding = base.to_owned();
        let mut suffix = 2;

        while !is_free(&binding) {
            binding = format!("{base}{suffix}");
            suffix += 1;
        }

        binding
    }

    fn insert(&self, import: &Import, origin: &Origin) -> Result<Vec<Edit>> {
        self.insertion
            .insert(&self.declaration(import, origin)?)
            .map_err(|error| Error::Refused(error.message.into_owned()))
    }

    fn edits(&self, import: &Import, origin: &Origin) -> Result<Vec<TextEdit>> {
        let edits = self.insert(import, origin)?;

        Ok(self.place.snapshot.edits(self.place.file, edits))
    }

    fn repairs(&self, is_type: bool) -> Result<Vec<Repair>> {
        let mut repairs = Vec::new();

        for candidate in self.matches(is_type)? {
            if candidate.import.name() != self.place.prefix() {
                continue;
            }

            if let Some(origin) = self.origin(&candidate.import)? {
                repairs.push(Repair {
                    title: self.title(&candidate.import),
                    edits: self.insert(&candidate.import, &origin)?,
                    rank: candidate.rank,
                });
            }
        }

        Ok(repairs)
    }

    fn title(&self, import: &Import) -> String {
        let name = import.name();

        match import.module() {
            None => format!("Import service `{name}`"),

            Some(path) => {
                let path = self.place.snapshot.relative(path);

                format!("Import `{name}` from `{path}`")
            }
        }
    }

    fn item(&self, candidate: &Candidate, position: usize) -> Result<Option<CompletionItem>> {
        let import = &candidate.import;
        let place = self.place;
        let snapshot = place.snapshot;

        let Some(origin) = self.origin(import)? else {
            return Ok(None);
        };

        let name = import.name();

        let mut additional = if self.is_lazy() {
            Vec::new()
        } else {
            self.edits(import, &origin)?
        };

        let start = snapshot.range(place.file, &place.word).start;
        let mut text = String::new();

        additional.retain(|edit| {
            let is_apart = edit.range.start != start;

            if !is_apart {
                text.push_str(&edit.new_text);
            }

            is_apart
        });

        text.push_str(name);

        let text_edit = if text.len() == name.len() {
            place.edit(&place.word, text)
        } else {
            CompletionItemTextEdit::TextEdit(TextEdit {
                range: snapshot.range(place.file, &place.word),
                new_text: text,
            })
        };

        let detail = match import {
            Import::Member(..) | Import::Type(..) => format!("{}.{name}", origin.expression),
            Import::Service(_) | Import::Module(_) => origin.expression,
        };

        Ok(Some(CompletionItem {
            label: name.to_owned(),
            label_details: import.module().map(|path| CompletionItemLabelDetails {
                description: Some(snapshot.relative(path)),
                ..CompletionItemLabelDetails::default()
            }),
            kind: Some(match import {
                Import::Module(_) => CompletionItemKind::Module,
                Import::Type(..) => CompletionItemKind::Interface,
                Import::Member(..) if candidate.is_function => CompletionItemKind::Function,
                Import::Member(..) | Import::Service(_) => CompletionItemKind::Variable,
            }),
            detail: Some(detail),
            insert_text_format: Some(InsertTextFormat::PlainText),
            text_edit: Some(text_edit),
            additional_text_edits: (!additional.is_empty()).then_some(additional),
            sort_text: Some(format!("~{position:03}")),
            data: Some(serde_json::to_value(import)?),
            ..CompletionItem::default()
        }))
    }
}

pub(crate) fn missing(snapshot: &Snapshot, path: &Path, file: &File) -> Result<Vec<Missing>> {
    if snapshot.settings.imports == settings::Imports::Off {
        return Ok(Vec::new());
    }

    let names = file.names();
    let known = snapshot.library.names(&snapshot.project, path)?;

    let found = names
        .globals()
        .filter(|(index, global)| {
            let name = file.tree().text(global.name);

            let is_known = match global.space {
                Space::Value => known.symbols.has_value(name),
                Space::Type => known.symbols.has_type(name),
            };

            let is_declared = names
                .uses(Target::Global(*index))
                .iter()
                .any(|usage| matches!(usage.access, Access::Write | Access::Update));

            !is_known && !is_declared
        })
        .flat_map(|(index, global)| {
            names
                .uses(Target::Global(index))
                .iter()
                .map(|usage| Missing {
                    range: file.node(usage.node),
                    space: global.space,
                })
        })
        .collect();

    Ok(found)
}

pub(crate) fn repairs(
    snapshot: &Snapshot,
    path: &Path,
    file: &File,
    missing: &Missing,
) -> Result<Vec<Repair>> {
    let place = Place::after(snapshot, path, file, missing.range.clone());
    let settings = snapshot.project.settings(path)?;

    let Some(imports) = Imports::new(&place, &settings.format)? else {
        return Ok(Vec::new());
    };

    imports.repairs(missing.space == Space::Type)
}

pub(crate) fn completed(snapshot: &Snapshot, path: &Path, file: &File) -> Result<File> {
    let mut snapshot = snapshot.clone();
    let mut file = file.clone();
    let mut skipped = HashSet::new();

    loop {
        snapshot.proceed()?;

        let Some(next) = missing(&snapshot, path, &file)?
            .into_iter()
            .find(|missing| {
                !skipped.contains(&(missing.space, file.text()[missing.range.clone()].to_owned()))
            })
        else {
            return Ok(file);
        };

        skipped.insert((next.space, file.text()[next.range.clone()].to_owned()));

        let edits = match repairs(&snapshot, path, &file, &next)?.as_slice() {
            [first, second, ..] if first.rank == second.rank => continue,
            [first, ..] => first.edits.clone(),
            [] => continue,
        };

        file = File::new(Edit::apply(file.text(), edits));
        snapshot.project = snapshot.project.edit(path, Some(file.clone()))?;
    }
}

fn name(path: &Path) -> Option<&str> {
    let stem = path.file_stem()?.to_str()?;

    let name = if stem == "init" {
        path.parent()?.file_name()?.to_str()?
    } else {
        stem
    };

    is_name(name).then_some(name)
}

fn distance(from: &Path, to: &Path) -> usize {
    let from = from.parent().unwrap_or(from).components();
    let to = to.parent().unwrap_or(to).components();

    let common = from
        .clone()
        .zip(to.clone())
        .take_while(|(left, right)| left == right)
        .count();

    from.count() + to.count() - 2 * common
}

fn imported<'file>(
    place: &Place<'file>,
    insertion: &Insertion<'file>,
) -> Result<HashMap<PathBuf, Option<&'file str>>> {
    let Snapshot {
        project, library, ..
    } = place.snapshot;

    let mut found: HashMap<Range<usize>, Option<PathBuf>> = HashMap::new();
    let mut imported = HashMap::new();

    for module in project.modules(place.path)? {
        for import in project.imports(&module, library)? {
            let path = import.module.map(|module| module.path);

            if let Some(path) = &path {
                imported.insert(path.clone(), None);
            }

            found
                .entry(import.range)
                .and_modify(|known| {
                    if *known != path {
                        *known = None;
                    }
                })
                .or_insert(path);
        }
    }

    for (name, range) in insertion.modules() {
        if let Some(path) = found.remove(&range).flatten() {
            imported.entry(path).and_modify(|binding| {
                binding.get_or_insert(name);
            });
        }
    }

    Ok(imported)
}

fn members(snapshot: &Snapshot, path: &Path, is_imported: bool, depth: usize) -> Vec<Export> {
    let project = &snapshot.project;

    let Ok(exports) = project.exports(path) else {
        return Vec::new();
    };

    if !exports.is_complete
        && is_imported
        && let Some(view) = &snapshot.view
        && let Ok(members) = view.members(project, path)
        && !members.is_empty()
    {
        return members;
    }

    let source = depth
        .checked_sub(1)
        .and_then(|depth| Some((source(snapshot, path, &exports)?, depth)));

    match source {
        Some((module, depth)) => members(snapshot, &module.path, is_imported, depth),
        None => exports.members.clone(),
    }
}

fn source(snapshot: &Snapshot, path: &Path, exports: &Exports) -> Option<Module> {
    let range = exports.source.as_ref()?;
    let project = &snapshot.project;
    let module = project.modules(path).ok()?.into_iter().next()?;

    project
        .imports(&module, &snapshot.library)
        .ok()?
        .into_iter()
        .find(|import| import.range == *range)?
        .module
}

pub(crate) fn prepare(snapshot: &Snapshot) -> Result<()> {
    let imports = snapshot.settings.imports;

    if imports == settings::Imports::Off {
        return Ok(());
    }

    let modules = snapshot.project.importable()?;

    if imports == settings::Imports::All {
        modules
            .par_iter()
            .take_any_while(|_| snapshot.proceed().is_ok())
            .for_each(|module| {
                if let Err(error) = snapshot.project.exports(&module.path) {
                    tracing::debug!("{}", Error::failed(&error));
                }
            });
    }

    if let Some(path) = snapshot.documents.keys().next() {
        snapshot.project.style(path)?;
    }

    Ok(())
}
