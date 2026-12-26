use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use cxx::SharedPtr;
use instar_project::{Classes, Module, Project};
use instar_syntax::{Change, Export, File};
use line_index::{LineCol, LineIndex};

use super::{
    Error,
    bridge::native::{self, Aspect, HintKind, Parameter, Point, Suggestions},
    environment::Library,
    flags::Flags,
    graph::Files,
};

/// Code in a file.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Declaration {
    /// File with the code.
    pub path: PathBuf,

    /// Byte range in the file, as it was checked.
    pub range: Range<usize>,
}

/// Name or value at a position, or what a suggestion stands for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Description {
    /// Byte range of the name, which is empty for suggestions.
    pub range: Range<usize>,

    /// Type, or what follows the name where a function is declared.
    pub text: String,

    /// Text that tells overloads apart in documentation, or an empty text.
    pub signature: String,

    /// Class or named table that has the member, or an empty text.
    pub owner: String,

    /// Symbol that documents it, or an empty text.
    pub documentation: String,

    /// Where it is declared, if that is in a checked file.
    pub declaration: Option<Declaration>,

    /// Parameters or arguments of a type alias.
    pub arguments: Vec<String>,

    /// Whether `text` continues a function declaration.
    pub is_function: bool,

    /// Whether the function is called with a colon.
    pub is_method: bool,

    /// Whether its members matter more than its type.
    pub is_namespace: bool,
}

/// One way to call a function.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Signature {
    /// Byte offset of the called function.
    pub start: usize,

    /// Symbol that documents the function, or an empty text.
    pub documentation: String,

    /// Text that tells overloads apart in documentation.
    pub key: String,

    /// Whether Luau chose this overload.
    pub is_chosen: bool,

    /// Whether it always returns exactly one value.
    pub is_single: bool,

    /// Types that it returns.
    pub returns: String,

    /// Where it is declared, if that is in a checked file.
    pub declaration: Option<Declaration>,

    /// Names of generic types.
    pub generics: Vec<String>,

    /// Parameters without the receiver of a method call.
    pub parameters: Vec<Parameter>,
}

/// Inferred fact to show beside code.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hint {
    /// What it is about.
    pub kind: HintKind,

    /// Byte offset to show it at.
    pub offset: usize,

    /// Name of the parameter, or an empty text.
    pub name: String,

    /// Type, or an empty text.
    pub text: String,
}

/// Types as they were after a check, which later checks do not change.
#[derive(Clone)]
pub struct View(Arc<Shared>);

struct Shared {
    native: SharedPtr<native::View>,
    names: HashMap<Module, String>,
    paths: HashMap<String, PathBuf>,
    libraries: HashMap<String, Library>,
    files: Files,
    _flags: Arc<Flags>,
}

/// Position in code that may be newer than the types.
pub struct Cursor<'view> {
    view: &'view Shared,
    project: &'view Project,
    classes: &'view dyn Classes,
    module: Module,
    name: &'view str,
    file: File,
    offset: usize,
    code: OnceCell<Code>,
}

struct Code {
    source: SharedPtr<native::Source>,
    imports: Vec<native::Import>,
}

impl View {
    pub(crate) fn new(
        native: SharedPtr<native::View>,
        names: HashMap<Module, String>,
        libraries: HashMap<String, Library>,
        files: Files,
        flags: Arc<Flags>,
    ) -> Self {
        let checked: HashSet<_> = names.keys().map(|module| &module.path).collect();

        let files = files
            .into_iter()
            .filter(|(path, _)| checked.contains(path))
            .collect();

        let mut paths = HashMap::with_capacity(names.len());

        for (module, name) in &names {
            paths
                .entry(name.clone())
                .or_insert_with(|| module.path.clone());
        }

        Self(Arc::new(Shared {
            native,
            names,
            paths,
            libraries,
            files,
            _flags: flags,
        }))
    }

    /// Returns the checked text of a file.
    #[must_use]
    pub fn text(&self, path: &Path) -> Option<&Arc<str>> {
        match self.0.files.get(path) {
            Some(code) => Some(&code.text),
            None => self.library(path).map(|library| &library.text),
        }
    }

    /// Returns whether a file declares what code can use without importing it.
    #[must_use]
    pub fn is_library(&self, path: &Path) -> bool {
        self.library(path).is_some()
    }

    fn library(&self, path: &Path) -> Option<&Library> {
        self.0
            .libraries
            .values()
            .find(|library| library.path == path)
    }

    /// Prepares questions about a position in the current text of a file.
    ///
    /// Places that share the file get their own cursors if its types differ there. There are none if
    /// it was never checked.
    ///
    /// # Errors
    /// A file or setting is unavailable.
    pub fn at<'view>(
        &'view self,
        project: &'view Project,
        classes: &'view dyn Classes,
        path: &Path,
        offset: usize,
    ) -> Result<Vec<Cursor<'view>>, Error> {
        let file = project.file(path)?;

        Ok(self
            .modules(project, path)?
            .into_iter()
            .map(|(module, name)| Cursor {
                view: &self.0,
                project,
                classes,
                file: file.clone(),
                module,
                name,
                offset,
                code: OnceCell::new(),
            })
            .collect())
    }

    /// Returns what Luau inferred in a file, except for code that changed since the check.
    ///
    /// # Errors
    /// Luau failed, or a file or setting is unavailable.
    pub fn hints(&self, project: &Project, path: &Path) -> Result<Vec<Hint>, Error> {
        let (Some((_, name)), Some(text)) = (self.module(project, path)?, self.text(path)) else {
            return Ok(Vec::new());
        };

        let lines = LineIndex::new(text);
        let current = project.text(path)?;
        let change = (*text != current).then(|| Change::new(text, &current));
        let hints = self.0.native.hints(name)?;

        Ok(hints
            .into_iter()
            .filter_map(|hint| {
                let offset = offset(&lines, &hint.position);

                Some(Hint {
                    kind: hint.kind,
                    offset: change.map_or(Some(offset), |change| change.after(offset))?,
                    name: hint.name,
                    text: hint.text,
                })
            })
            .collect())
    }

    /// Returns what the value that a module returns certainly has, if the module was checked.
    ///
    /// # Errors
    /// Luau failed, or a setting is unavailable.
    pub fn members(&self, project: &Project, path: &Path) -> Result<Vec<Export>, Error> {
        let Some((_, name)) = self.module(project, path)? else {
            return Ok(Vec::new());
        };

        Ok(self
            .0
            .native
            .fields(name)?
            .into_iter()
            .map(|field| Export {
                name: field.name,
                is_function: field.is_function,
            })
            .collect())
    }

    /// Returns where the code at each offset of the current text is declared, if a checked file does.
    ///
    /// A member takes the place of the ones that the code names.
    ///
    /// # Errors
    /// Luau failed, or a file or setting is unavailable.
    pub fn origins(
        &self,
        project: &Project,
        path: &Path,
        offsets: &[usize],
        aspect: Aspect,
        member: Option<&str>,
    ) -> Result<Vec<Option<Declaration>>, Error> {
        let mut result = vec![None; offsets.len()];

        let (Some((_, name)), Some(text)) = (self.module(project, path)?, self.text(path)) else {
            return Ok(result);
        };

        let change = Change::new(text, &project.text(path)?);
        let lines = LineIndex::new(text);

        let (positions, points): (Vec<_>, Vec<_>) = offsets
            .iter()
            .enumerate()
            .filter_map(|(position, offset)| Some((position, change.before(*offset)?)))
            .map(|(index, offset)| (index, point(&lines, offset)))
            .unzip();

        let found = self
            .0
            .native
            .origins(name, &points, aspect, member.unwrap_or_default())?;

        let mut indexes = HashMap::new();

        for (position, declaration) in positions.into_iter().zip(&found) {
            result[position] = self.0.locate(declaration, &mut indexes);
        }

        Ok(result)
    }

    fn module(&self, project: &Project, path: &Path) -> Result<Option<(Module, &str)>, Error> {
        Ok(self.modules(project, path)?.into_iter().next())
    }

    fn modules(&self, project: &Project, path: &Path) -> Result<Vec<(Module, &str)>, Error> {
        let mut seen = HashSet::new();

        Ok(project
            .modules(path)?
            .into_iter()
            .filter_map(|module| {
                let name = self.0.names.get(&module)?.as_str();

                seen.insert(name).then_some((module, name))
            })
            .collect())
    }
}

impl Cursor<'_> {
    /// Returns the file as it is now.
    #[must_use]
    pub fn file(&self) -> &File {
        &self.file
    }

    /// Describes the name or value at the position.
    ///
    /// # Errors
    /// Luau failed, or a setting is unavailable.
    pub fn describe(&self) -> Result<Option<Description>, Error> {
        if let Some((place, change, lines)) = self.unchanged() {
            let found = self.view.native.describe(&place, &SharedPtr::null())?;
            let start = change.after(offset(&lines, &found.start));
            let end = change.after(offset(&lines, &found.end));

            if let (Some(start), Some(end)) = (start, end) {
                return Ok(self.description(found, start..end));
            }
        }

        let code = self.code()?;
        let found = self.view.native.describe(&self.place(code), &code.source)?;
        let lines = self.file.lines();
        let range = offset(lines, &found.start)..offset(lines, &found.end);

        Ok(self.description(self.settled(found), range))
    }

    /// Returns what may continue the code.
    ///
    /// # Errors
    /// Luau failed, or a setting is unavailable.
    pub fn suggest(&self) -> Result<Suggestions, Error> {
        let code = self.code()?;
        let mut found = self.view.native.suggest(&self.place(code), &code.source)?;

        found
            .entries
            .sort_unstable_by(|left, right| left.label.cmp(&right.label));

        Ok(found)
    }

    /// Describes a suggestion.
    ///
    /// # Errors
    /// Luau failed, or a setting is unavailable.
    pub fn detail(&self, label: &str) -> Result<Option<Description>, Error> {
        let code = self.code()?;

        let found = self
            .view
            .native
            .detail(&self.place(code), &code.source, label)?;

        Ok(self.description(self.settled(found), self.offset..self.offset))
    }

    /// Returns the overloads of the function that is called with the argument at the position.
    ///
    /// # Errors
    /// Luau failed, or a setting is unavailable.
    pub fn signatures(&self) -> Result<Vec<Signature>, Error> {
        if let Some((place, change, lines)) = self.unchanged() {
            let found = self.view.native.signatures(&place, &SharedPtr::null())?;

            let signatures: Vec<_> = found
                .into_iter()
                .filter_map(|found| {
                    let start = change.after(offset(&lines, &found.start))?;

                    Some(self.signature(found, start))
                })
                .collect();

            if !signatures.is_empty() {
                return Ok(signatures);
            }
        }

        let code = self.code()?;

        let found = self
            .view
            .native
            .signatures(&self.place(code), &code.source)?;

        Ok(found
            .into_iter()
            .map(|found| {
                let start = offset(self.file.lines(), &found.start);

                self.signature(found, start)
            })
            .collect())
    }

    fn code(&self) -> Result<&Code, Error> {
        if let Some(code) = self.code.get() {
            return Ok(code);
        }

        let code = Code {
            source: native::parse(
                self.file.text(),
                self.project.is_definition(&self.module.path)?,
            )?,
            imports: self
                .project
                .imports(&self.module, self.classes)?
                .into_iter()
                .map(|import| native::Import {
                    is_absent: false,
                    argument: import.range.start,
                    module: import
                        .module
                        .and_then(|module| self.view.names.get(&module).cloned())
                        .unwrap_or_default(),
                })
                .collect(),
        };

        Ok(self.code.get_or_init(|| code))
    }

    fn place<'code>(&'code self, code: &'code Code) -> native::Place<'code> {
        let changed = self
            .view
            .files
            .get(&self.module.path)
            .map_or(0, |code| Change::new(&code.text, self.file.text()).start());

        let position = position(self.file.lines(), self.offset);

        native::Place {
            module: self.name,
            line: position.line,
            column: position.col,
            changed: point(self.file.lines(), changed),
            text: self.file.text(),
            imports: &code.imports,
        }
    }

    fn settled(&self, mut found: native::Description) -> native::Description {
        let Some(declaration) = self.view.declaration(&found.declaration) else {
            return found;
        };

        let is_moved = self.view.files.get(&self.module.path).is_some_and(|code| {
            declaration.range.end > Change::new(&code.text, self.file.text()).start()
        });

        if declaration.path == self.module.path && is_moved {
            found.declaration.module.clear();
        }

        found
    }

    fn unchanged(&self) -> Option<(native::Place<'_>, Change, LineIndex)> {
        let checked = &self.view.files.get(&self.module.path)?.text;
        let change = Change::new(checked, self.file.text());
        let lines = LineIndex::new(checked);
        let changed = point(&lines, change.start());
        let position = position(&lines, change.before(self.offset)?);

        Some((
            native::Place {
                module: self.name,
                line: position.line,
                column: position.col,
                changed,
                text: checked,
                imports: &[],
            },
            change,
            lines,
        ))
    }

    fn signature(&self, found: native::Signature, start: usize) -> Signature {
        Signature {
            start,
            documentation: found.documentation,
            key: found.key,
            is_chosen: found.is_chosen,
            is_single: found.is_single,
            returns: found.returns,
            declaration: self.view.declaration(&found.declaration),
            generics: found.generics,
            parameters: found.parameters,
        }
    }

    fn description(&self, found: native::Description, range: Range<usize>) -> Option<Description> {
        found.is_found.then(|| Description {
            range,
            text: found.text,
            signature: found.signature,
            owner: found.owner,
            documentation: found.documentation,
            declaration: self.view.declaration(&found.declaration),
            arguments: found.arguments,
            is_function: found.is_function,
            is_method: found.is_method,
            is_namespace: found.is_namespace,
        })
    }
}

impl Shared {
    fn declaration(&self, found: &native::Declaration) -> Option<Declaration> {
        self.locate(found, &mut HashMap::new())
    }

    fn locate<'view>(
        &'view self,
        found: &native::Declaration,
        indexes: &mut HashMap<&'view Path, LineIndex>,
    ) -> Option<Declaration> {
        let (path, text) = if let Some(path) = self.paths.get(&found.module) {
            (path, &self.files.get(path)?.text)
        } else {
            let library = self.libraries.get(&found.module)?;

            (&library.path, &library.text)
        };

        let lines = indexes.entry(path).or_insert_with(|| LineIndex::new(text));

        Some(Declaration {
            path: path.clone(),
            range: offset(lines, &found.start)..offset(lines, &found.end),
        })
    }
}

fn position(lines: &LineIndex, offset: usize) -> LineCol {
    let offset = lines.len().min((offset as u32).into());

    lines.line_col(offset)
}

fn point(lines: &LineIndex, offset: usize) -> Point {
    let LineCol { line, col } = position(lines, offset);

    Point { line, column: col }
}

fn offset(lines: &LineIndex, point: &Point) -> usize {
    lines
        .offset(LineCol {
            line: point.line,
            col: point.column,
        })
        .unwrap_or(lines.len())
        .into()
}
