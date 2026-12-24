use std::{ops::Range, path::Path};

use gen_lsp_types::{Contents, Hover, HoverParams};
use instar_syntax::{BindingKind, File, Target, ancestry, comments, is_name};
use instar_types::Description;
use vermis::tree::{NodeIndex, NodeKind};

use super::{
    Result, Snapshot,
    documentation::{Article, name},
    markup::Markup,
};

pub(crate) fn hover(snapshot: &Snapshot, parameters: &HoverParams) -> Result<Option<Hover>> {
    let place = &parameters.text_document_position_params;
    let path = snapshot.path(&place.text_document.uri)?;
    let file = snapshot.project.file(&path)?;
    let offset = snapshot.anchor(&file, place.position);

    let markup = Markup::negotiate(&snapshot.client, "/textDocument/hover/contentFormat");

    Ok(
        text(snapshot, &path, offset, markup)?.map(|(range, text)| Hover {
            contents: Contents::MarkupContent(markup.content(text)),
            range: Some(snapshot.range(&file, &range)),
        }),
    )
}

pub(crate) fn text(
    snapshot: &Snapshot,
    path: &Path,
    offset: usize,
    markup: Markup,
) -> Result<Option<(Range<usize>, String)>> {
    let file = snapshot.project.file(path)?;

    let descriptions = snapshot.descriptions(path, offset)?;

    let Some(range) = descriptions.first().map(|found| found.range.clone()) else {
        return Ok(None);
    };

    let mut sections = Vec::new();

    for found in &descriptions {
        let subject = Subject::new(&file, found);
        let article = subject.article(snapshot, path)?;

        let title = if subject.is_library() {
            markup.bold(&subject.title())
        } else {
            markup.code(&subject.title())
        };

        let text = article.map_or_default(|article| article.render(found.is_method, markup));

        for section in [title, text] {
            if !sections.contains(&section) {
                sections.push(section);
            }
        }
    }

    Ok(Some((range, markup.join(&sections))))
}

struct Subject<'file> {
    file: &'file File,
    found: &'file Description,

    text: &'file str,

    node: Option<NodeIndex>,
    parent: Option<NodeIndex>,
}

impl<'file> Subject<'file> {
    fn new(file: &'file File, found: &'file Description) -> Self {
        let nodes = ancestry(file, found.range.start);

        let position = nodes
            .iter()
            .rposition(|node| file.node(*node) == found.range);

        Self {
            file,
            found,
            text: &file.text()[found.range.clone()],
            node: position.map(|position| nodes[position]),
            parent: position
                .and_then(|position| position.checked_sub(1))
                .map(|position| nodes[position]),
        }
    }

    fn binding(&self) -> Option<&instar_syntax::Binding> {
        let names = self.file.names();

        match names.target(self.node?)? {
            Target::Binding(binding) => Some(names.binding(binding)),
            Target::Global(_) => None,
        }
    }

    fn declaration(&self) -> Option<usize> {
        let binding = self.binding()?;

        let is_documented = matches!(
            binding.kind,
            BindingKind::Variable
                | BindingKind::Function
                | BindingKind::Class
                | BindingKind::Alias
                | BindingKind::TypeFunction
        );

        is_documented
            .then_some(binding.name)?
            .map(|name| self.file.node(name).start)
    }

    fn article(&self, snapshot: &Snapshot, path: &Path) -> Result<Option<Article>> {
        let found = self.found;

        let own = self
            .declaration()
            .and_then(|start| comments(self.file, start));

        if let Some(text) = own {
            return Ok(Some(Article::parse(&text)));
        }

        let is_described = self.binding().is_none() || self.is_type() || found.is_function;

        let article = Article::find(
            snapshot,
            path,
            &found.documentation,
            &found.signature,
            found.declaration.as_ref().filter(|_| is_described),
        )?;

        let Some(value) = self.value().filter(|_| article.is_none()) else {
            return Ok(article);
        };

        let Some(found) = snapshot.describe(path, value)? else {
            return Ok(None);
        };

        Article::find(
            snapshot,
            path,
            &found.documentation,
            &found.signature,
            found.declaration.as_ref(),
        )
    }

    fn value(&self) -> Option<usize> {
        let value = self.binding().filter(|_| self.found.is_function)?.value?;

        match self.file.tree().node(value).kind() {
            NodeKind::Field { name, .. } => Some(self.file.node(name).start),
            _ => None,
        }
    }

    fn is_type(&self) -> bool {
        self.parent
            .is_some_and(|parent| match self.file.tree().node(parent).kind() {
                NodeKind::TypeName { namespace, .. } => namespace != self.node,
                NodeKind::TypeAlias { .. } => true,
                _ => false,
            })
    }

    fn is_library(&self) -> bool {
        self.found.is_namespace
            && !self.is_type()
            && self.binding().is_none()
            && name(&self.found.documentation).is_some()
    }

    fn title(&self) -> String {
        let found = self.found;
        let text = &found.text;

        if self.is_type() {
            return self.alias();
        }

        if self.is_library() {
            return name(&found.documentation).unwrap_or_default();
        }

        let binding = self.binding();

        let keyword = match binding.map(|binding| (binding.kind, binding.is_constant)) {
            Some((BindingKind::Variable | BindingKind::Function, true)) => "const ",
            Some((BindingKind::Variable | BindingKind::Function, false)) => "local ",
            _ => "",
        };

        if found.is_function {
            let is_declared = binding.is_some_and(|binding| binding.kind == BindingKind::Function);

            let keyword = if is_declared { keyword } else { "" };

            return format!("{keyword}function {}{text}", self.name());
        }

        if binding.is_some() {
            return format!("{keyword}{}: {text}", self.text);
        }

        if self.is_literal() {
            return text.clone();
        }

        format!("{}: {text}", self.name())
    }

    fn is_literal(&self) -> bool {
        self.node
            .is_none_or(|node| !matches!(self.file.tree().node(node).kind(), NodeKind::Name { .. }))
            && self.found.owner.is_empty()
    }

    fn alias(&self) -> String {
        let found = self.found;

        let namespace = self
            .parent
            .and_then(|parent| match self.file.tree().node(parent).kind() {
                NodeKind::TypeName { namespace, .. } => namespace,
                _ => None,
            });

        let is_declared =
            found.declaration.is_some() || namespace.is_some() || self.binding().is_some();

        if !is_declared || found.text == self.text {
            return found.text.clone();
        }

        let name = match namespace {
            Some(namespace) => format!(
                "{}.{}",
                &self.file.text()[self.file.node(namespace)],
                self.text
            ),

            None => self.text.to_owned(),
        };

        let arguments = if found.arguments.is_empty() {
            String::new()
        } else {
            format!("<{}>", found.arguments.join(", "))
        };

        format!("type {name}{arguments} = {}", found.text)
    }

    fn name(&self) -> String {
        let found = self.found;

        let is_documented =
            !found.documentation.contains("/globaltype/") || found.documentation.contains('.');

        let documented = name(&found.documentation).filter(|_| is_documented);

        let mut name = documented.unwrap_or_else(|| {
            let owner = if found.owner.is_empty() {
                self.receiver()
            } else {
                &found.owner
            };

            if owner.is_empty() {
                self.text.to_owned()
            } else if is_name(self.text) {
                format!("{owner}.{}", self.text)
            } else {
                format!("{owner}[{}]", self.text)
            }
        });

        if found.is_method
            && let Some(dot) = name.rfind('.')
        {
            name.replace_range(dot..=dot, ":");
        }

        name
    }

    fn receiver(&self) -> &'file str {
        let tree = self.file.tree();

        let range = match self.parent.map(|parent| tree.node(parent).kind()) {
            Some(NodeKind::Field { receiver, .. } | NodeKind::MethodCall { receiver, .. }) => {
                self.file.node(receiver)
            }

            Some(NodeKind::FunctionName { path, .. }) => {
                let Some(first) = tree.list(path).first() else {
                    return "";
                };

                let start = self.file.node(first.node).start;

                start..self.found.range.start.saturating_sub(1).max(start)
            }

            _ => return "",
        };

        let text = &self.file.text()[range];

        if text.split('.').all(is_name) {
            text
        } else {
            ""
        }
    }
}
