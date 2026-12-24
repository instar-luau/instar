use std::{cmp::Ordering, collections::HashSet, ops::Range};

use instar_syntax::{Access, Edit, Error, File, Names, Scope, Space, Target, Tool, regions};

use vermis::{
    token::{Token, TokenKind},
    tree::{ListEntry, NodeIndex, NodeKind, Tree},
};

use super::{
    LineEnding, Options,
    engine::{exempt, format},
    imports::{Imports, header},
    statements::lines,
};

/// Imports at the top of a file, where unfinished code below them can add more.
pub struct Insertion<'file> {
    file: &'file File,
    options: &'file Options,

    lines: Vec<Range<usize>>,

    start: usize,

    taken: HashSet<(Space, &'file str)>,
    used: HashSet<&'file str>,
}

impl<'file> Insertion<'file> {
    /// Finds the imports before an offset, or nothing if code cannot be added there.
    ///
    /// # Panics
    /// Panics if the offset lies outside the text.
    #[must_use]
    pub fn new(file: &'file File, options: &'file Options, before: usize) -> Option<Self> {
        let exempt = exempt(file, &regions(file, Tool::Format).ok()?);
        let entries = statements(file.tree());
        let imports = Imports::new(file, options);
        let start = start(file, &imports);

        if start > before {
            return None;
        }

        let count = imports.count(entries, &exempt);

        let mut lines: Vec<_> = lines(file, &entries[..count])
            .into_iter()
            .map_while(|line| line.filter(|line| line.end <= before))
            .zip(entries)
            .map(|(line, entry)| {
                let code = file.node(entry.node).start;

                detached(file.text(), line.start.max(start), code)..line.end
            })
            .collect();

        while let (Some(first), Some(last)) = (lines.first(), lines.last())
            && File::new(&file.text()[first.start..last.end])
                .errors()
                .next()
                .is_some()
        {
            lines.pop();
        }

        let (taken, used) = names(file, before);

        Some(Self {
            file,
            options,
            lines,
            start,
            taken,
            used,
        })
    }

    /// Returns where the last import ends, or where the first one goes.
    #[must_use]
    pub fn end(&self) -> usize {
        self.lines.last().map_or(self.start, |line| line.end)
    }

    /// Returns the name of each required module with the range of its path.
    pub fn modules(&self) -> impl Iterator<Item = (&'file str, Range<usize>)> {
        let tree = self.file.tree();

        statements(tree)[..self.lines.len()]
            .iter()
            .filter_map(move |entry| {
                let (NodeKind::Local {
                    bindings, values, ..
                }
                | NodeKind::Constant {
                    bindings, values, ..
                }) = tree.node(entry.node).kind()
                else {
                    return None;
                };

                let ([binding], [value]) = (tree.list(bindings), tree.list(values)) else {
                    return None;
                };

                let NodeKind::Binding { name, .. } = tree.node(binding.node).kind() else {
                    return None;
                };

                let NodeKind::Call { arguments, .. } = tree.node(value.node).kind() else {
                    return None;
                };

                let NodeKind::Arguments { values, .. } = tree.node(arguments).kind() else {
                    return None;
                };

                let [path] = tree.list(values) else {
                    return None;
                };

                (!is_changed(self.file.names(), self.file.names().target(name)?))
                    .then(|| (text(self.file, name), self.file.node(path.node)))
            })
    }

    /// Returns whether an import cannot have a name because the unfinished code sees another
    /// declaration of it, or the file declares it at the top level.
    #[must_use]
    pub fn is_taken(&self, space: Space, name: &str) -> bool {
        self.taken.contains(&(space, name))
    }

    /// Returns whether a name appears anywhere, other than as a field or method.
    #[must_use]
    pub fn is_used(&self, name: &str) -> bool {
        self.used.contains(name)
    }

    /// Adds import statements, each where sorting would put it but below what it depends on.
    /// Existing code stays the same.
    ///
    /// # Errors
    /// The statements have a syntax error.
    pub fn insert(&self, statements: &str) -> Result<Vec<Edit>, Error> {
        let text = self.file.text();
        let line_ending = line_ending(self.file).unwrap_or(self.options.line_ending);

        let options = Options {
            line_ending,
            ..self.options.clone()
        };

        let ending = match line_ending {
            LineEnding::LineFeed => "\n",
            LineEnding::CarriageReturnLineFeed => "\r\n",
        };

        let mut merged = match (self.lines.first(), self.lines.last()) {
            (Some(first), Some(last)) => text[first.start..last.end].to_owned(),
            _ => String::new(),
        };

        merged.push_str(ending);
        merged.push_str(&format(&File::new(statements), &options)?);

        let merged = File::new(merged);

        Ok(Placement::new(&merged, &options, self.lines.len()).edits(self, ending))
    }
}

struct Placement<'file> {
    file: &'file File,
    imports: Imports<'file>,
    entries: &'file [ListEntry],
    existing: usize,
    order: Vec<usize>,
}

impl<'file> Placement<'file> {
    fn new(file: &'file File, options: &'file Options, existing: usize) -> Self {
        let entries = statements(file.tree());
        let imports = Imports::new(file, options);
        let mut order: Vec<_> = (0..existing).collect();

        for new in existing..entries.len() {
            let position = order
                .iter()
                .rposition(|other| {
                    is_dependent(file, entries[new].node, entries[*other].node)
                        || imports.compare(entries[*other].node, entries[new].node)
                            != Some(Ordering::Greater)
                })
                .map_or(0, |last| last + 1);

            order.insert(position, new);
        }

        Self {
            file,
            imports,
            entries,
            existing,
            order,
        }
    }

    fn is_separate(&self, left: usize, right: usize) -> bool {
        self.imports
            .is_separate(self.entries[left].node, self.entries[right].node)
    }

    fn edits(&self, insertion: &Insertion<'_>, ending: &str) -> Vec<Edit> {
        let mut edits = Vec::new();
        let mut position: usize = 0;

        for added in self
            .order
            .chunk_by(|left, right| (*left < self.existing) == (*right < self.existing))
        {
            let previous = position.checked_sub(1).map(|index| self.order[index]);
            position += added.len();

            if added[0] >= self.existing {
                let next = self.order.get(position).copied();

                self.add(added, previous, next, insertion, ending, &mut edits);
            }
        }

        edits
    }

    fn add(
        &self,
        added: &[usize],
        previous: Option<usize>,
        next: Option<usize>,
        insertion: &Insertion<'_>,
        ending: &str,
        edits: &mut Vec<Edit>,
    ) {
        let text = insertion.file.text();
        let above = previous.map(|index| insertion.lines[index].end);
        let below = next.map(|index| insertion.lines[index].start);

        let is_apart_above = previous.is_some_and(|index| self.is_separate(index, added[0]));

        let is_apart_below =
            next.is_some_and(|index| self.is_separate(added[added.len() - 1], index));

        let has_blank = above
            .zip(below)
            .is_some_and(|(above, below)| is_blank(text, above, below));

        if has_blank
            && !is_apart_above
            && !is_apart_below
            && let Some(split) =
                (1..added.len()).find(|index| self.is_separate(added[index - 1], added[*index]))
        {
            let (upper, lower) = added.split_at(split);

            for (added, offset) in [(upper, above), (lower, below)] {
                let offset = offset.expect("blank line without imports around it");

                edits.push(Edit {
                    range: offset..offset,
                    replacement: self.join(added, ending),
                });
            }

            return;
        }

        let (offset, has_blank_above, has_blank_below) = match (above, below) {
            (Some(_), Some(below)) if is_apart_above && !is_apart_below => {
                (below, !has_blank, false)
            }

            (Some(above), _) => (above, is_apart_above, is_apart_below && !has_blank),
            (None, Some(below)) => (below, false, is_apart_below),

            (None, None) => (
                insertion.start,
                false,
                !text[insertion.start..].trim().is_empty(),
            ),
        };

        let mut replacement = String::new();

        if offset > insertion.file.start() && !text[..offset].ends_with('\n') {
            replacement.push_str(ending);
        }

        if has_blank_above {
            replacement.push_str(ending);
        }

        replacement.push_str(&self.join(added, ending));

        if has_blank_below {
            replacement.push_str(ending);
        }

        edits.push(Edit {
            range: offset..offset,
            replacement,
        });
    }

    fn join(&self, added: &[usize], ending: &str) -> String {
        let mut result = String::new();

        for (position, index) in added.iter().enumerate() {
            if position > 0 && self.is_separate(added[position - 1], *index) {
                result.push_str(ending);
            }

            result.push_str(text(self.file, self.entries[*index].node));
            result.push_str(ending);
        }

        result
    }
}

fn statements<'tree>(tree: &'tree Tree<'_>) -> &'tree [ListEntry] {
    if let NodeKind::Root { block, .. } = tree.node(tree.root()).kind()
        && let NodeKind::Block { statements } = tree.node(block).kind()
    {
        tree.list(statements)
    } else {
        &[]
    }
}

fn start(file: &File, imports: &Imports<'_>) -> usize {
    let tree = file.tree();
    let code = file.range(tree.tokens[0].span()).start;
    let header = header(file);

    let start = header.checked_sub(1).map_or(file.start(), |last| {
        line_after(file.text(), file.range(tree.comments[last].span()).end)
    });

    if tree.tokens[0].kind == TokenKind::EndOfFile {
        return code;
    }

    let code = tree.comments[header..]
        .iter()
        .find(|comment| imports.is_directive(**comment))
        .map_or(code, |comment| file.range(comment.span()).start.min(code));

    detached(file.text(), start.min(code), code)
}

fn detached(text: &str, start: usize, statement: usize) -> usize {
    let mut line = start;
    let mut result = start;

    while let Some(length) = text[line..statement].find('\n') {
        let next = line + length + 1;

        if text[line..next].trim().is_empty() {
            result = next;
        }

        line = next;
    }

    result
}

fn line_ending(file: &File) -> Option<LineEnding> {
    let tree = file.tree();

    let is_inside = |tokens: &[Token], offset: usize| {
        let next = tokens.partition_point(|token| token.span().end <= offset);

        tokens
            .get(next)
            .is_some_and(|token| token.span().start <= offset)
    };

    let newline = tree
        .source
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'\n')
        .map(|(offset, _)| offset)
        .find(|offset| !is_inside(&tree.tokens, *offset) && !is_inside(&tree.comments, *offset))?;

    Some(if tree.source[..newline].ends_with(b"\r") {
        LineEnding::CarriageReturnLineFeed
    } else {
        LineEnding::LineFeed
    })
}

fn line_after(text: &str, position: usize) -> usize {
    text[position..]
        .find('\n')
        .map_or(text.len(), |newline| position + newline + 1)
}

fn is_blank(text: &str, start: usize, end: usize) -> bool {
    text[start..end]
        .split_inclusive('\n')
        .any(|line| line.trim().is_empty())
}

fn text(file: &File, node: NodeIndex) -> &str {
    &file.text()[file.node(node)]
}

fn is_changed(names: &Names, target: Target) -> bool {
    names
        .uses(target)
        .iter()
        .any(|usage| matches!(usage.access, Access::Write | Access::Update))
}

fn is_dependent(file: &File, statement: NodeIndex, declaration: NodeIndex) -> bool {
    let names = file.names();
    let statement = file.node(statement);

    names
        .bindings()
        .filter(|(_, binding)| binding.declaration == declaration)
        .any(|(index, _)| {
            names.uses(Target::Binding(index)).iter().any(|usage| {
                let usage = file.node(usage.node);

                statement.start <= usage.start && usage.end <= statement.end
            })
        })
}

fn names(file: &File, offset: usize) -> (HashSet<(Space, &str)>, HashSet<&str>) {
    let names = file.names();
    let mut taken = HashSet::new();
    let mut used = HashSet::new();

    let is_visible = |scope: &Scope| {
        let range = file.node(scope.node);

        scope.parent.is_none() || (range.start <= offset && offset <= range.end)
    };

    for (_, binding) in names.bindings() {
        let Some(name) = binding.name.map(|name| text(file, name)) else {
            continue;
        };

        used.insert(name);

        if is_visible(names.scope(binding.scope)) {
            taken.insert((binding.kind.space(), name));
        }
    }

    for (index, global) in names.globals() {
        let name = text(file, global.name);

        used.insert(name);

        if is_changed(names, Target::Global(index)) {
            taken.insert((global.space, name));
        }
    }

    (taken, used)
}
