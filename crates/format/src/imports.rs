use std::{cmp::Ordering, collections::HashSet, ops::Range};

use instar_syntax::{Access, File, Target, string, unwrap};

use vermis::{
    token::{Token, TokenKind},
    tree::{ListEntry, NodeIndex, NodeKind, TokenIndex, Tree},
};

use super::{BlankLines, Options, Order};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Kind {
    Service,
    Module,
    Member,
    Type,
}

struct Import {
    kind: Kind,
    group: usize,
    path: String,
    name: NodeIndex,
}

pub(crate) struct Run {
    pub(crate) range: Range<usize>,

    pub(crate) order: Vec<usize>,

    pub(crate) comments: Vec<Range<usize>>,
}

struct Segments {
    imports: Vec<Option<Import>>,
    comments: Vec<Range<usize>>,
    starts: Vec<usize>,
}

pub(crate) struct Imports<'file> {
    file: &'file File,
    options: &'file Options,
}

impl<'file> Imports<'file> {
    pub(crate) fn new(file: &'file File, options: &'file Options) -> Self {
        Self { file, options }
    }

    pub(crate) fn is_sorted(&self) -> bool {
        self.options.order != Order::Preserve
    }

    pub(crate) fn is_separate(&self, left: NodeIndex, right: NodeIndex) -> bool {
        let Some((left_kind, right_kind)) = self.kind(left).zip(self.kind(right)) else {
            return false;
        };

        let has_groups = self.options.order == Order::Grouped
            && self.options.blank_lines == BlankLines::BetweenGroups
            && left_kind != Kind::Service;

        if left_kind == right_kind && !has_groups {
            return false;
        }

        self.import(left)
            .zip(self.import(right))
            .is_some_and(|(left, right)| left.kind != right.kind || left.group != right.group)
    }

    pub(crate) fn count(&self, entries: &[ListEntry], regions: &[Range<usize>]) -> usize {
        let candidates = entries
            .iter()
            .take_while(|entry| self.kind(entry.node).is_some())
            .count();

        let segments = self.segments(&entries[..candidates], regions);

        match segments.imports.first() {
            Some(Some(_)) => segments.starts[1],
            _ => 0,
        }
    }

    pub(crate) fn compare(&self, left: NodeIndex, right: NodeIndex) -> Option<Ordering> {
        self.import(left)
            .zip(self.import(right))
            .map(|(left, right)| self.order(&left, &right))
    }

    fn order(&self, left: &Import, right: &Import) -> Ordering {
        let kind = (left.kind, left.group).cmp(&(right.kind, right.group));

        if self.is_sorted() {
            kind.then_with(|| left.path.cmp(&right.path))
        } else {
            kind
        }
    }

    fn segments(&self, entries: &[ListEntry], regions: &[Range<usize>]) -> Segments {
        let tree = self.file.tree();
        let mut comments: Vec<Range<usize>> = Vec::with_capacity(entries.len());
        let mut imports = Vec::with_capacity(entries.len());
        let mut starts = Vec::new();

        for (position, entry) in entries.iter().enumerate() {
            let span = tree.node(entry.node).span();
            let region = regions.partition_point(|region| region.end <= span.start);

            let is_exempt = regions
                .get(region)
                .is_some_and(|next| next.start < span.end);

            let code = region.checked_sub(1).map_or(0, |last| regions[last].end);

            let start = match comments.last() {
                Some(previous) => previous.end,
                None => self.leading(*entry),
            };

            let after = tree
                .comments
                .partition_point(|comment| comment.span().start < code);

            let range = start.max(after)..trailing(tree, *entry);

            let has_directive = tree.comments[range.clone()]
                .iter()
                .any(|comment| self.is_directive(*comment));

            let import = if is_exempt || has_directive {
                None
            } else {
                self.import(entry.node)
            };

            let is_apart = position
                .checked_sub(1)
                .is_none_or(|previous| tree.node(entries[previous].node).span().end < code);

            if is_apart || import.is_none() || imports.last().is_some_and(Option::is_none) {
                starts.push(position);
            }

            imports.push(import);
            comments.push(range);
        }

        starts.push(entries.len());

        Segments {
            imports,
            comments,
            starts,
        }
    }

    pub(crate) fn runs(&self, entries: &[ListEntry], regions: &[Range<usize>]) -> Vec<Run> {
        let Segments {
            imports,
            comments,
            starts,
        } = self.segments(entries, regions);

        let mut runs = Vec::new();

        for bounds in starts.windows(2) {
            let range = bounds[0]..bounds[1];
            let run = &imports[range.clone()];

            let mut names = HashSet::new();

            let is_unique = run.iter().flatten().all(|import| {
                names.insert((
                    import.kind == Kind::Type,
                    self.file.tree().text(import.name),
                ))
            });

            if range.len() < 2 || !is_unique {
                continue;
            }

            let mut order: Vec<_> = range.clone().collect();

            order.sort_by(|left, right| {
                imports[*left]
                    .as_ref()
                    .zip(imports[*right].as_ref())
                    .map_or(Ordering::Equal, |(left, right)| self.order(left, right))
            });

            runs.push(Run {
                comments: comments[range.clone()].to_vec(),
                range,
                order,
            });
        }

        runs
    }

    fn leading(&self, entry: ListEntry) -> usize {
        let tree = self.file.tree();

        match tree.node(entry.node).tokens().start.get() {
            0 => header(self.file),

            token => {
                let end = tree.tokens[token - 1].span().end;

                tree.comments
                    .partition_point(|comment| comment.span().start < end)
            }
        }
    }

    pub(crate) fn is_directive(&self, comment: Token) -> bool {
        let text = &self.file.text()[self.file.range(comment.span())];
        let body = text.trim_start_matches('-').trim_start();

        comment.kind == TokenKind::Comment
            && ["!", "format:", "stylua:", "instar-"]
                .iter()
                .any(|prefix| body.starts_with(prefix))
    }

    fn kind(&self, node: NodeIndex) -> Option<Kind> {
        let tree = self.file.tree();

        let values = match tree.node(node).kind() {
            NodeKind::TypeAlias { .. } => return Some(Kind::Type),
            NodeKind::Local { values, .. } | NodeKind::Constant { values, .. } => values,
            _ => return None,
        };

        let [value] = tree.list(values) else {
            return None;
        };

        match tree.node(value.node).kind() {
            NodeKind::MethodCall { method, .. } if tree.text(method) == b"GetService" => {
                Some(Kind::Service)
            }

            NodeKind::Call { callee, .. } if tree.text(unwrap(tree, callee)) == b"require" => {
                Some(Kind::Module)
            }

            NodeKind::Field { .. } | NodeKind::Index { .. } => Some(Kind::Member),
            _ => None,
        }
    }

    fn import(&self, node: NodeIndex) -> Option<Import> {
        let tree = self.file.tree();
        let kind = self.kind(node)?;

        let (name, path) = match tree.node(node).kind() {
            NodeKind::TypeAlias {
                name, annotation, ..
            } => {
                let NodeKind::TypeName {
                    namespace: Some(namespace),
                    ..
                } = tree.node(annotation).kind()
                else {
                    return None;
                };

                (name, self.origin(namespace)?)
            }

            NodeKind::Local {
                bindings, values, ..
            }
            | NodeKind::Constant {
                bindings, values, ..
            } => {
                let ([binding], [value]) = (tree.list(bindings), tree.list(values)) else {
                    return None;
                };

                let NodeKind::Binding {
                    name,
                    annotation: None,
                    ..
                } = tree.node(binding.node).kind()
                else {
                    return None;
                };

                if self.is_shadowing(name) {
                    return None;
                }

                let path = match kind {
                    Kind::Service => self.service(value.node)?,
                    Kind::Module => self.module(value.node)?,
                    Kind::Member | Kind::Type => self.origin(value.node)?,
                };

                (name, path)
            }

            _ => return None,
        };

        let group = if self.options.order == Order::Grouped && kind != Kind::Service {
            self.options
                .groups
                .iter()
                .position(|group| group.contains(&path))
                .unwrap_or(self.options.groups.len())
        } else {
            0
        };

        Some(Import {
            kind,
            group,
            path,
            name,
        })
    }

    fn is_shadowing(&self, name: NodeIndex) -> bool {
        let names = self.file.names();

        matches!(
            self.file.tree().text(name),
            b"require" | b"script" | b"game" | b"workspace"
        ) || !matches!(
            names.target(name),
            Some(Target::Binding(index)) if names.binding(index).shadows.is_none()
        )
    }

    fn global(&self, node: NodeIndex) -> Option<&'file str> {
        let names = self.file.names();
        let node = unwrap(self.file.tree(), node);

        let target = names
            .target(node)
            .filter(|target| matches!(target, Target::Global(_)))?;

        names
            .uses(target)
            .iter()
            .all(|usage| usage.access != Access::Write)
            .then(|| &self.file.text()[self.file.node(node)])
    }

    fn value(&self, node: NodeIndex) -> NodeIndex {
        let names = self.file.names();
        let mut node = unwrap(self.file.tree(), node);

        while let Some(target @ Target::Binding(index)) = names.target(node)
            && names
                .uses(target)
                .iter()
                .all(|usage| !matches!(usage.access, Access::Write | Access::Update))
            && let Some(value) = names.binding(index).value
        {
            node = unwrap(self.file.tree(), value);
        }

        node
    }

    fn service(&self, node: NodeIndex) -> Option<String> {
        let tree = self.file.tree();

        match tree.node(node).kind() {
            NodeKind::MethodCall {
                receiver,
                method,
                arguments,
                ..
            } if self.global(receiver) == Some("game") && tree.text(method) == b"GetService" => {
                self.string(self.argument(arguments)?)
            }

            _ => None,
        }
    }

    fn module(&self, node: NodeIndex) -> Option<String> {
        let NodeKind::Call { callee, arguments } = self.file.tree().node(node).kind() else {
            return None;
        };

        if self.global(callee) != Some("require") {
            return None;
        }

        let argument = self.argument(arguments)?;

        self.string(argument).or_else(|| self.instance(argument))
    }

    fn origin(&self, node: NodeIndex) -> Option<String> {
        let mut node = self.value(node);

        loop {
            node = match self.file.tree().node(node).kind() {
                NodeKind::Field { receiver, .. } => self.value(receiver),

                NodeKind::Index { receiver, key, .. } => {
                    self.string(key)?;

                    self.value(receiver)
                }

                _ => return self.module(node),
            };
        }
    }

    fn instance(&self, node: NodeIndex) -> Option<String> {
        let tree = self.file.tree();
        let node = self.value(node);

        match tree.node(node).kind() {
            NodeKind::Name { .. } => self
                .global(node)
                .filter(|name| matches!(*name, "script" | "game" | "workspace"))
                .map(str::to_owned),

            NodeKind::Field { receiver, name, .. } => Some(format!(
                "{}/{}",
                self.instance(receiver)?,
                &self.file.text()[self.file.node(name)]
            )),

            NodeKind::Index { receiver, key, .. } => Some(format!(
                "{}/{}",
                self.instance(receiver)?,
                self.string(key)?
            )),

            NodeKind::MethodCall {
                receiver,
                method,
                arguments,
                ..
            } => {
                let path = self.instance(receiver)?;
                let name = self.string(self.argument(arguments)?)?;

                let is_lookup = match tree.text(method) {
                    b"WaitForChild" => true,
                    b"GetService" => path == "game",
                    _ => false,
                };

                is_lookup.then(|| format!("{path}/{name}"))
            }

            _ => None,
        }
    }

    fn argument(&self, node: NodeIndex) -> Option<NodeIndex> {
        let tree = self.file.tree();

        let NodeKind::Arguments { values, .. } = tree.node(node).kind() else {
            return None;
        };

        match tree.list(values) {
            [value] => Some(value.node),
            _ => None,
        }
    }

    fn string(&self, node: NodeIndex) -> Option<String> {
        String::from_utf8(string(self.file.tree(), node)?.into_owned()).ok()
    }
}

pub(crate) fn header(file: &File) -> usize {
    let tree = file.tree();
    let first = tree.tokens[0].span().start;

    tree.comments
        .iter()
        .take_while(|comment| {
            comment.span().start < first
                && comment.kind == TokenKind::Comment
                && comment.bytes(tree.source).starts_with(b"--!")
        })
        .count()
}

pub(crate) fn trailing(tree: &Tree<'_>, entry: ListEntry) -> usize {
    let last = entry.separator.map_or_else(
        || tree.node(entry.node).tokens().end.get() - 1,
        TokenIndex::get,
    );

    let mut end = tree.tokens[last].span().end;
    let next = tree.tokens[last + 1].span().start;

    let mut position = tree
        .comments
        .partition_point(|comment| comment.span().start < end);

    while let Some(comment) = tree.comments.get(position)
        && comment.span().start < next
        && !tree.source[end..comment.span().start].contains(&b'\n')
    {
        end = comment.span().end;
        position += 1;
    }

    position
}
