use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    fs, mem,
    path::{Path, PathBuf},
    rc::Rc,
    result,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use instar_bridge::Frontend;

use instar_core::{
    analysis::Edit as SourceEdit,
    lint,
    settings::resolution::Generator,
    workspace::{
        Access, Generators, Layers, Observations, Purpose, Sourcemap, SymbolOutcome, Workspace,
        is_source,
    },
};

use serde::{
    Serialize,
    de::{DeserializeOwned, IgnoredAny},
};

use serde_json::Value;
use tokio_util::sync::CancellationToken;

use tower_lsp_server::{
    gen_lsp_types::{
        DocumentChange, Edit, OptionalVersionedTextDocumentIdentifier, SemanticToken,
        TextDocumentEdit, TextDocumentIdentifier, TextEdit, Uri, WorkspaceEdit,
    },
    jsonrpc::{Error, Result},
};

use super::{
    configuration::Configuration,
    discovery::{Discovery, Index},
    document::{self, Document, Encoding, Store},
    editing::Plan,
    error::{failure, reason},
};

static GENERATION: AtomicU64 = AtomicU64::new(0);
static REVISION: AtomicU64 = AtomicU64::new(1);

type Tokens = VecDeque<(String, Vec<SemanticToken>)>;

pub(super) struct Project {
    pub(super) workspace: Rc<Workspace>,
    pub(super) generators: Generators,
    pub(super) documents: Store,
    pub(super) discovery: Discovery,
    pub(super) configuration: Configuration,
    pub(super) capabilities: Arc<Value>,
    pub(super) encoding: Encoding,
    pub(super) generation: u64,
    pub(super) invalidation: u64,
    pub(super) observed: BTreeMap<String, Arc<str>>,
    pub(super) tokens: BTreeMap<String, Tokens>,
    pub(super) plan: Option<Plan>,
    pub(super) published: BTreeSet<String>,
    pub(super) should_index: bool,
    pub(super) nested: BTreeSet<PathBuf>,
    native_dependencies: BTreeSet<PathBuf>,
    native_reload_dependencies: BTreeSet<PathBuf>,
    native_observations: Option<Arc<Observations>>,
    revision: u64,
}

impl Project {
    pub(super) fn new(
        root: &Path,
        layers: Option<Layers>,
        configuration: Configuration,
        capabilities: Arc<Value>,
        encoding: Encoding,
        generators: Generators,
    ) -> Result<Self> {
        let workspace = Workspace::interactive(root, layers)
            .map_err(failure)?
            .with_generators(generators.clone());

        let generation = generation()?;

        Ok(Self {
            workspace: Rc::new(workspace),
            generators,
            documents: Store::default(),
            discovery: Discovery::default(),
            configuration,
            capabilities,
            encoding,
            generation,
            invalidation: generation,
            observed: BTreeMap::new(),
            tokens: BTreeMap::new(),
            plan: None,
            published: BTreeSet::new(),
            should_index: true,
            nested: BTreeSet::new(),
            native_dependencies: BTreeSet::new(),
            native_reload_dependencies: BTreeSet::new(),
            native_observations: None,
            revision: 0,
        })
    }

    pub(super) fn module(&self, uri: &Uri) -> Result<String> {
        if let Some(module) = self.documents.module(uri) {
            return Ok(module.clone());
        }

        let path = document::path(uri)?;
        let module = self.workspace.normalize(&path).map_err(failure)?;

        if self.has_source(&module) || !path.try_exists().map_err(failure)? {
            return Ok(module);
        }

        self.workspace.module(&path).map_err(failure)
    }

    pub(super) fn has_source(&self, module: &str) -> bool {
        is_source(Path::new(module))
            && (self.documents.get(module).is_some() || self.observed.contains_key(module))
    }

    pub(super) fn snapshot(&mut self, module: &str) -> Result<Document> {
        self.document(module)?
            .ok_or_else(|| Error::invalid_params(format!("Source is unavailable for `{module}`.")))
    }

    pub(super) fn document(&mut self, module: &str) -> Result<Option<Document>> {
        if let Some(document) = self.documents.get(module) {
            return Ok(Some(document.clone()));
        }

        let source = match self.observed.get(module) {
            Some(source) => Arc::clone(source),

            None => match self.workspace.source(module).map_err(failure)? {
                Some(source) => source,
                None => return Ok(None),
            },
        };

        let revision = self.advance()?;
        let document = Document::new(document::uri(Path::new(module))?, source, None, revision)?;
        self.documents.insert(module.to_owned(), document.clone());

        Ok(Some(document))
    }

    pub(super) fn adopt(&mut self, module: String, document: Document) {
        self.revision = self.revision.max(document.revision);
        self.documents.insert(module, document);
    }

    pub(super) fn is_owner(&self, module: &str) -> bool {
        let path = Path::new(module);

        !self.nested.iter().any(|root| path.starts_with(root))
            && (self.should_index && path.starts_with(self.workspace.directory())
                || self
                    .documents
                    .owned()
                    .get(module)
                    .is_some_and(|document| document.version.is_some()))
    }

    pub(super) fn index(&self) -> Result<Arc<Vec<String>>> {
        if let Some(modules) = self.discovery.index.as_ref().and_then(|index| index.get()) {
            return Ok(Arc::clone(modules));
        }

        let mut modules: BTreeSet<_> =
            if self.should_index && self.workspace.directory().try_exists().map_err(failure)? {
                self.workspace
                    .select(&[], Purpose::Index, Access::Read)
                    .map_err(failure)?
                    .into_keys()
                    .collect()
            } else {
                BTreeSet::new()
            };

        modules.extend(
            self.documents
                .owned()
                .iter()
                .filter(|(_, document)| document.version.is_some())
                .map(|(module, _)| module.clone()),
        );

        let modules: Vec<_> = modules
            .into_iter()
            .filter(|module| self.is_owner(module))
            .collect();

        let modules = Arc::new(modules);

        if let Some(index) = &self.discovery.index {
            return Ok(Arc::clone(index.get_or_init(|| modules)));
        }

        Ok(modules)
    }

    pub(super) fn findings(
        &self,
        module: &str,
        document: &Document,
    ) -> Result<result::Result<Arc<[lint::Finding]>, lint::Failure>> {
        let settings = self.workspace.linting(module).map_err(failure)?;
        let symbols = self.workspace.symbols(module).map_err(failure)?;

        let symbols = match symbols {
            SymbolOutcome::Ready(symbols) => symbols,
            SymbolOutcome::Invalid(invalid) => return Err(failure(invalid.error)),
        };

        Ok(document.findings(settings, symbols))
    }

    pub(super) fn can_reuse(&self, uri: &Uri) -> bool {
        self.documents.module(uri).is_some() && self.workspace.generators().is_empty()
    }

    pub(super) fn has_capability(&self, pointer: &str) -> bool {
        self.capabilities.pointer(pointer).and_then(Value::as_bool) == Some(true)
    }

    pub(super) fn data(
        &self,
        module: &str,
        document: &Document,
        value: impl Serialize,
    ) -> Result<Value> {
        serde_json::to_string(&(module, document.revision, self.invalidation, value))
            .map(Value::String)
            .map_err(failure)
    }

    pub(super) fn resolve<ValueType: DeserializeOwned>(
        &self,
        data: Option<&Value>,
    ) -> Result<Option<(String, ValueType)>> {
        let (module, revision, invalidation, value) = resolution(data)?;

        if invalidation != self.invalidation
            || self
                .documents
                .get(&module)
                .is_none_or(|document| revision != document.revision)
        {
            return Ok(None);
        }

        Ok(Some((module, value)))
    }

    pub(super) fn edits(
        &mut self,
        changes: BTreeMap<String, Vec<SourceEdit>>,
    ) -> Result<WorkspaceEdit> {
        let mut documents = Vec::new();
        let mut unversioned = HashMap::new();

        for (module, mut edits) in changes {
            let document = self.snapshot(&module)?;

            if document.version.is_none()
                && fs::read_to_string(&module).map_err(failure)?.as_str() != document.text.as_ref()
            {
                return Err(Error::content_modified());
            }

            edits.sort_by_key(|edit| (edit.range.start, edit.range.end));

            if edits.windows(2).any(|pair| {
                pair[0].range.end > pair[1].range.start
                    || pair[0].range.is_empty() && pair[0].range.start == pair[1].range.start
            }) {
                return Err(Error::invalid_params("Workspace edits overlap."));
            }

            let edits: Vec<_> = edits
                .into_iter()
                .map(|edit| {
                    Ok(TextEdit {
                        range: document.range(edit.range, self.encoding)?,
                        new_text: edit.replacement,
                    })
                })
                .collect::<Result<_>>()?;

            if self.has_capability("/workspace/workspaceEdit/documentChanges") {
                documents.push(DocumentChange::TextDocumentEdit(TextDocumentEdit {
                    text_document: OptionalVersionedTextDocumentIdentifier {
                        version: document.version,
                        text_document_identifier: TextDocumentIdentifier { uri: document.uri },
                    },
                    edits: edits.into_iter().map(Edit::TextEdit).collect(),
                }));
            } else {
                unversioned.insert(document.uri, edits);
            }
        }

        Ok(WorkspaceEdit {
            changes: (!unversioned.is_empty()).then_some(unversioned),
            document_changes: (!documents.is_empty()).then_some(documents),
            change_annotations: None,
        })
    }

    pub(super) fn advance(&mut self) -> Result<u64> {
        self.revision = REVISION
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |revision| {
                revision.checked_add(1)
            })
            .map_err(|_revision| Error::internal_error())?;

        Ok(self.revision)
    }

    pub(super) fn changed(&mut self) -> Result<()> {
        self.discovery.changed();

        self.edited()
    }

    pub(super) fn edited(&mut self) -> Result<()> {
        self.generation = generation()?;
        self.plan = None;

        Ok(())
    }

    pub(super) fn invalidate(&mut self, module: &str) {
        self.workspace.invalidate(module);
        self.observed.remove(module);
        self.native_observations = None;
        self.discovery.invalidate(module);

        if self
            .documents
            .get(module)
            .is_some_and(|document| document.version.is_none())
        {
            self.documents.remove(module);
        }
    }

    pub(super) fn reload(&mut self) -> Result<()> {
        let workspace = Rc::get_mut(&mut self.workspace)
            .ok_or_else(|| reason("Workspace in use during settings reload."))?;

        workspace.reload().map_err(failure)?;

        let generators = self.generators.fork(&CancellationToken::new());
        let previous = mem::replace(&mut self.generators, generators);

        workspace.set_generators(self.generators.clone());

        self.documents.discard_closed();

        self.tokens.clear();
        self.discovery = Discovery::default();

        self.changed()?;
        self.invalidation = self.generation;
        self.observed.clear();
        self.native_dependencies.clear();
        self.native_reload_dependencies.clear();
        self.native_observations = None;

        previous.shutdown().map_err(failure)
    }

    pub(super) fn advance_generators(&mut self) -> Result<()> {
        let workspace = Rc::get_mut(&mut self.workspace)
            .ok_or_else(|| reason("Workspace in use during sourcemap refresh."))?;

        if self.generators.advance().map_err(failure)? {
            workspace.set_generated(self.generators.snapshots());
            self.tokens.clear();
            self.changed()?;
            self.invalidation = self.generation;
        }

        Ok(())
    }

    pub(super) fn dependencies(&self) -> BTreeSet<PathBuf> {
        let mut dependencies = self.workspace.dependencies();
        dependencies.extend(self.native_dependencies.iter().cloned());
        dependencies.extend(self.native_reload_dependencies.iter().cloned());

        dependencies
    }

    pub(super) fn reload_dependencies(&self) -> BTreeSet<PathBuf> {
        let mut dependencies = self.workspace.reload_dependencies();
        dependencies.extend(self.native_reload_dependencies.iter().cloned());

        dependencies
    }

    pub(super) fn capture(&self) -> Snapshot {
        Snapshot {
            root: self.workspace.directory().to_owned(),
            layers: self.workspace.layers().cloned(),
            generators: self.generators.clone(),
            generated: self.generators.snapshots(),
            documents: self
                .documents
                .owned()
                .iter()
                .filter(|(_, document)| document.version.is_some())
                .map(|(module, document)| (module.clone(), document.clone()))
                .collect(),
            borrowed: self.documents.borrowed().clone(),
            configuration: self.configuration.clone(),
            capabilities: Arc::clone(&self.capabilities),
            encoding: self.encoding,
            generation: self.generation,
            invalidation: self.invalidation,
            published: self.published.clone(),
            index: self.discovery.index.clone(),
            should_index: self.should_index,
            nested: self.nested.clone(),
        }
    }

    pub(super) fn apply(&mut self, snapshot: Snapshot, frontend: &mut Frontend<'_>) -> Result<()> {
        let is_current = self.generation == snapshot.generation;

        if !is_current
            && !matches!((&self.discovery.index, &snapshot.index), (Some(previous), Some(current)) if Arc::ptr_eq(previous, current))
        {
            self.discovery.changed();
        }

        self.discovery.apply(is_current);
        let mut should_refresh = false;
        let mut should_replace = false;

        for (module, _) in self.documents.open() {
            if !snapshot.documents.contains_key(module) && !snapshot.borrowed.contains_key(module) {
                self.workspace.remove_source(module);
                self.discovery.invalidate(module);
                frontend.invalidate(module).map_err(failure)?;
                should_refresh = true;
            }
        }

        for (module, document) in snapshot.documents.iter().chain(&snapshot.borrowed) {
            if let Some(previous) = self
                .documents
                .get(module)
                .filter(|document| document.version.is_some())
            {
                if Arc::ptr_eq(&previous.text, &document.text) || previous.text == document.text {
                    should_replace |= previous.revision != document.revision
                        || previous.uri != document.uri
                        || previous.version != document.version
                        || self.documents.owned().contains_key(module)
                            != snapshot.documents.contains_key(module);

                    continue;
                }
            } else {
                should_refresh = true;
            }

            should_replace = true;
            let has_changed = self.workspace.snapshot(module).as_ref() != Some(&document.text);

            if !self.workspace.update_source(module, &document.text) {
                let identity = self
                    .workspace
                    .set_source(Path::new(module), Arc::clone(&document.text))
                    .map_err(failure)?;

                if identity != *module {
                    return Err(Error::content_modified());
                }
            }

            if has_changed {
                self.discovery.invalidate(module);
                frontend.invalidate(module).map_err(failure)?;
            }
        }

        if should_replace || should_refresh {
            self.documents
                .replace(snapshot.documents, snapshot.borrowed);
        }

        self.configuration = snapshot.configuration;
        self.capabilities = snapshot.capabilities;
        self.encoding = snapshot.encoding;

        self.published = snapshot.published;

        self.generation = snapshot.generation;
        self.invalidation = snapshot.invalidation;
        self.should_index = snapshot.should_index;
        self.nested = snapshot.nested;

        if should_refresh {
            self.discovery = Discovery::default();
            frontend.refresh().map_err(failure)?;
        }

        self.discovery.index = snapshot.index;

        Ok(())
    }

    pub(super) fn feedback(&self) -> Feedback {
        Feedback {
            observations: self.workspace.observations(),
            published: self.published.clone(),
        }
    }

    pub(super) fn accept(
        &mut self,
        feedback: Feedback,
        should_observe: bool,
        should_publish: bool,
    ) {
        if self
            .native_observations
            .as_ref()
            .is_none_or(|previous| !Arc::ptr_eq(previous, &feedback.observations))
        {
            merge(
                &mut self.native_dependencies,
                &feedback.observations.dependencies,
            );

            if self.native_observations.as_ref().is_none_or(|previous| {
                !Arc::ptr_eq(
                    &previous.reload_dependencies,
                    &feedback.observations.reload_dependencies,
                )
            }) {
                merge(
                    &mut self.native_reload_dependencies,
                    &feedback.observations.reload_dependencies,
                );
            }

            if should_observe {
                for (module, source) in &feedback.observations.sources {
                    if self
                        .observed
                        .get(module)
                        .is_none_or(|observed| !Arc::ptr_eq(observed, source))
                    {
                        self.observed.insert(module.clone(), Arc::clone(source));
                    }
                }
            }
        }

        if should_publish {
            self.native_observations = Some(feedback.observations);
            self.published = feedback.published;
        }
    }
}

pub(super) struct Snapshot {
    pub(super) root: PathBuf,
    index: Option<Index>,
    pub(super) layers: Option<Layers>,
    pub(super) generators: Generators,
    pub(super) generated: BTreeMap<Generator, Arc<Sourcemap>>,
    pub(super) documents: BTreeMap<String, Document>,
    pub(super) borrowed: BTreeMap<String, Document>,
    pub(super) configuration: Configuration,
    pub(super) capabilities: Arc<Value>,
    pub(super) encoding: Encoding,
    pub(super) generation: u64,
    pub(super) invalidation: u64,
    pub(super) published: BTreeSet<String>,
    pub(super) should_index: bool,
    pub(super) nested: BTreeSet<PathBuf>,
}

pub(super) struct Feedback {
    pub(super) observations: Arc<Observations>,
    pub(super) published: BTreeSet<String>,
}

fn resolution<ValueType: DeserializeOwned>(
    data: Option<&Value>,
) -> Result<(String, u64, u64, ValueType)> {
    let value = data
        .and_then(Value::as_str)
        .ok_or_else(|| Error::invalid_params("Expected item data for resolution."))?;

    serde_json::from_str(value).map_err(|error| Error::invalid_params(error.to_string()))
}

pub(super) fn resolved_uri(data: Option<&Value>) -> Result<Uri> {
    let (module, _, _, _) = resolution::<IgnoredAny>(data)?;

    document::uri(Path::new(&module))
}

fn merge(target: &mut BTreeSet<PathBuf>, paths: &BTreeSet<PathBuf>) {
    let missing: Vec<_> = paths.difference(target).cloned().collect();
    target.extend(missing);
}

fn generation() -> Result<u64> {
    GENERATION
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |generation| {
            generation.checked_add(1)
        })
        .map_err(|_generation| Error::internal_error())
}
