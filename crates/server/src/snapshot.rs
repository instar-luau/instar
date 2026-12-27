use std::{
    collections::{BTreeMap, BTreeSet, HashMap, hash_map::Entry},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use gen_lsp_types::{
    DocumentChange, Edit as Replacement, Location, OptionalVersionedTextDocumentIdentifier,
    Position, Range as Span, TextDocumentEdit, TextDocumentIdentifier, TextDocumentPositionParams,
    TextEdit, Uri, WorkspaceEdit,
};

use instar_assets::Library;
use instar_project::Project;
use instar_syntax::{Change, Edit, File, members, siblings};
use instar_types::{Aspect, Declaration, Description, Monitor, View};
use line_index::LineIndex;

use super::{Client, Document, Error, Result, Settings, document};

#[derive(Clone)]
pub(crate) struct Snapshot {
    pub(crate) project: Project,

    pub(crate) view: Option<View>,

    pub(crate) library: Library,
    pub(crate) settings: Arc<Settings>,
    pub(crate) client: Arc<Client>,

    pub(crate) documents: Arc<HashMap<PathBuf, Document>>,

    pub(crate) monitor: Monitor,
    pub(crate) is_current: bool,
    pub(crate) revision: u64,
}

impl Snapshot {
    pub(crate) fn path(&self, uri: &Uri) -> Result<PathBuf> {
        Ok(self.project.identify(&document::path(uri)?)?)
    }

    pub(crate) fn open(&self, uri: &Uri) -> Result<(PathBuf, File)> {
        let path = self.path(uri)?;
        let file = self.project.file(&path)?;

        Ok((path, file))
    }

    pub(crate) fn locate(
        &self,
        place: &TextDocumentPositionParams,
    ) -> Result<(PathBuf, File, usize)> {
        let (path, file) = self.open(&place.text_document.uri)?;
        let offset = self.anchor(&file, place.position);

        Ok((path, file, offset))
    }

    pub(crate) fn uri(&self, path: &Path) -> Result<Uri> {
        match self.documents.get(path) {
            Some(document) => Ok(document.uri.clone()),
            None => document::uri(path),
        }
    }

    pub(crate) fn relative(&self, path: &Path) -> String {
        path.strip_prefix(self.project.root())
            .unwrap_or(path)
            .display()
            .to_string()
    }

    pub(crate) fn offset(&self, file: &File, position: Position) -> usize {
        self.client
            .encoding
            .offset(file.text(), file.lines(), position)
    }

    pub(crate) fn range(&self, file: &File, range: &Range<usize>) -> Span {
        self.client.encoding.range(file.text(), file.lines(), range)
    }

    pub(crate) fn bytes(&self, file: &File, range: Span) -> Range<usize> {
        self.client.encoding.bytes(file.text(), file.lines(), range)
    }

    pub(crate) fn edits(
        &self,
        file: &File,
        edits: impl IntoIterator<Item = Edit>,
    ) -> Vec<TextEdit> {
        edits
            .into_iter()
            .map(|edit| TextEdit {
                range: self.range(file, &edit.range),
                new_text: edit.replacement,
            })
            .collect()
    }

    pub(crate) fn current(&self, declaration: &Declaration) -> Result<Option<Range<usize>>> {
        let text = self.project.text(&declaration.path)?;
        let Range { start, end } = declaration.range;

        let Some(checked) = self
            .view
            .as_ref()
            .and_then(|view| view.text(&declaration.path))
            .filter(|checked| **checked != text)
        else {
            return Ok(Some(start..end));
        };

        let change = Change::new(checked, &text);

        Ok(change
            .after(start)
            .zip(change.after(end))
            .map(|(start, end)| start..end))
    }

    pub(crate) fn location(&self, path: &Path, range: &Range<usize>) -> Result<Location> {
        let text = self.project.text(path)?;

        Ok(Location {
            uri: self.uri(path)?,
            range: self
                .client
                .encoding
                .range(&text, &LineIndex::new(&text), range),
        })
    }

    pub(crate) fn anchor(&self, file: &File, position: Position) -> usize {
        let offset = self.offset(file, position);
        let text = file.text().as_bytes();
        let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';

        match offset.checked_sub(1) {
            Some(before)
                if !text.get(offset).is_some_and(is_name)
                    && text.get(before).is_some_and(is_name) =>
            {
                before
            }

            _ => offset,
        }
    }

    pub(crate) fn describe(&self, path: &Path, offset: usize) -> Result<Option<Description>> {
        Ok(self.descriptions(path, offset)?.into_iter().next())
    }

    pub(crate) fn descriptions(&self, path: &Path, offset: usize) -> Result<Vec<Description>> {
        let mut found = Vec::new();

        let Some(view) = &self.view else {
            return Ok(found);
        };

        let file = self.project.file(path)?;

        let member = members(&file)
            .into_iter()
            .find(|member| member.range.contains(&offset));

        let sibling = member
            .and_then(|member| Some((*siblings(&file).get(&member.range.start)?, member.range)));

        let place = sibling.as_ref().map_or(offset, |(sibling, _)| *sibling);

        for cursor in view.at(&self.project, &self.library, path, place)? {
            let Some(mut description) = cursor.describe()? else {
                continue;
            };

            if let Some((_, range)) = &sibling {
                description.range = range.clone();
            }

            if !found.contains(&description) {
                found.push(description);
            }
        }

        Ok(found)
    }

    pub(crate) fn is_library(&self, path: &Path) -> bool {
        self.view.as_ref().is_some_and(|view| view.is_library(path))
    }

    pub(crate) fn proceed(&self) -> Result<()> {
        if self.monitor.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }

    pub(crate) fn require(&self, paths: impl IntoIterator<Item = PathBuf>) -> Result<()> {
        let paths: BTreeSet<_> = paths.into_iter().collect();

        let is_known = |path: &PathBuf| {
            self.view
                .as_ref()
                .is_some_and(|view| view.text(path).is_some())
        };

        if paths.is_empty() || self.is_current && paths.iter().all(is_known) {
            Ok(())
        } else {
            Err(Error::Unchecked(paths))
        }
    }

    pub(crate) fn origins(
        &self,
        path: &Path,
        offsets: &[usize],
        aspect: Aspect,
        member: Option<&str>,
    ) -> Result<Vec<Option<Declaration>>> {
        let Some(view) = &self.view else {
            return Ok(vec![None; offsets.len()]);
        };

        let siblings = siblings(&self.project.file(path)?);

        let offsets: Vec<_> = offsets
            .iter()
            .map(|offset| *siblings.get(offset).unwrap_or(offset))
            .collect();

        let mut known = HashMap::new();

        view.origins(&self.project, path, &offsets, aspect, member)?
            .into_iter()
            .map(|declaration| {
                let Some(declaration) = declaration else {
                    return Ok(None);
                };

                match known.entry(declaration) {
                    Entry::Occupied(entry) => Ok(Option::clone(entry.get())),

                    Entry::Vacant(entry) => {
                        let found = self.settle(entry.key())?;

                        Ok(entry.insert(found).clone())
                    }
                }
            })
            .collect()
    }

    pub(crate) fn settle(&self, declaration: &Declaration) -> Result<Option<Declaration>> {
        let Some(range) = self.current(declaration)? else {
            return Ok(None);
        };

        let text = self.project.text(&declaration.path)?;
        let code = text.get(range.clone()).unwrap_or_default();

        let is_quoted = code.len() > 1
            && ['"', '\'']
                .into_iter()
                .any(|quote| code.starts_with(quote) && code.ends_with(quote));

        Ok(Some(Declaration {
            path: declaration.path.clone(),
            range: if is_quoted {
                range.start + 1..range.end - 1
            } else {
                range
            },
        }))
    }

    pub(crate) fn changes(&self, changes: BTreeMap<PathBuf, Vec<Edit>>) -> Result<WorkspaceEdit> {
        let mut edits = Vec::with_capacity(changes.len());

        for (path, changes) in changes {
            let text = self.project.text(&path)?;
            let lines = LineIndex::new(&text);

            let changes: Vec<_> = changes
                .into_iter()
                .map(|edit| TextEdit {
                    range: self.client.encoding.range(&text, &lines, &edit.range),
                    new_text: edit.replacement,
                })
                .collect();

            edits.push((path, changes));
        }

        if !self
            .client
            .supports("/workspace/workspaceEdit/documentChanges")
        {
            return Ok(WorkspaceEdit {
                changes: Some(
                    edits
                        .into_iter()
                        .map(|(path, edits)| Ok((self.uri(&path)?, edits)))
                        .collect::<Result<_>>()?,
                ),
                ..WorkspaceEdit::default()
            });
        }

        let documents = edits
            .into_iter()
            .map(|(path, edits)| {
                Ok(DocumentChange::TextDocumentEdit(TextDocumentEdit {
                    text_document: OptionalVersionedTextDocumentIdentifier {
                        version: self.documents.get(&path).map(|document| document.version),
                        text_document_identifier: TextDocumentIdentifier {
                            uri: self.uri(&path)?,
                        },
                    },
                    edits: edits.into_iter().map(Replacement::TextEdit).collect(),
                }))
            })
            .collect::<Result<_>>()?;

        Ok(WorkspaceEdit {
            document_changes: Some(documents),
            ..WorkspaceEdit::default()
        })
    }
}
