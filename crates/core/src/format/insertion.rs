use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
    ops::Range,
};

use vermis::tree::{NodeKind, Tree};

use crate::{
    format::{
        Edit, Error, Prepared,
        directives::{self, Kind},
        engine,
        imports::{self, Import, Imports},
        statements,
    },
    settings::format::LineEnding,
    syntax,
};

/// An import block that can be extended without changing the rest of a document.
pub struct Insertion<'source> {
    /// The original byte range occupied by the import block.
    pub range: Range<usize>,

    source: &'source str,
    tree: Tree<'source>,
    arguments: HashMap<Range<usize>, &'source str>,
    values: HashSet<String>,
    types: HashSet<String>,
    used: OnceCell<HashSet<&'source [u8]>>,
    imports: Vec<(Import, Range<usize>)>,
    end: usize,
}

impl Insertion<'_> {
    /// Find an unchanged module binding in this block by its require argument.
    #[must_use]
    pub fn binding(&self, argument: &Range<usize>) -> Option<String> {
        self.arguments.get(argument).map(|name| (*name).to_owned())
    }

    /// Whether a value name is declared locally or assigned globally.
    #[must_use]
    pub fn is_bound(&self, name: &str) -> bool {
        self.values.contains(name)
    }

    /// Whether a type name is already declared in the document.
    #[must_use]
    pub fn is_type_bound(&self, name: &str) -> bool {
        self.types.contains(name)
    }

    /// Whether a generated binding name is already present in the document.
    #[must_use]
    pub fn is_used(&self, name: &str) -> bool {
        self.is_bound(name)
            || self
                .used
                .get_or_init(|| {
                    self.tree
                        .tokens
                        .iter()
                        .map(|token| token.bytes(self.tree.source))
                        .collect()
                })
                .contains(name.as_bytes())
    }

    /// The line start where a declaration after every existing import would be inserted.
    #[must_use]
    pub const fn end(&self) -> usize {
        self.end
    }

    /// Insert a formatted declaration at its sorted position without changing existing lines.
    ///
    /// # Errors
    /// Returns invalid declaration syntax or failed formatting preservation checks.
    pub fn format(&self, declaration: &str, configuration: &Prepared) -> Result<Edit, Error> {
        let ending = match configuration.settings().line_ending {
            LineEnding::LineFeed => "\n",
            LineEnding::CarriageReturnLineFeed => "\r\n",
        };

        let formatted = engine::format(declaration, configuration)?;
        let mut replacement = formatted.trim_end().to_owned();
        replacement.push_str(ending);

        let tree = vermis::parse(formatted.as_bytes());

        let import = directives::collect(&tree).ok().and_then(|directives| {
            let NodeKind::Root { block, .. } = tree.node(tree.root).kind else {
                return None;
            };

            let NodeKind::Block { statements } = &tree.node(block).kind else {
                return None;
            };

            Imports::new(&tree).declaration(&tree, tree.list(statements).first()?.node, &directives)
        });

        let position = import.as_ref().map_or(self.imports.len(), |import| {
            self.imports
                .iter()
                .position(|(existing, _)| imports::compare(configuration, import, existing).is_lt())
                .unwrap_or(self.imports.len())
        });

        let previous = position.checked_sub(1).map(|index| &self.imports[index]);
        let next = self.imports.get(position);

        let is_separated = |left: &Import, right: &Import| {
            import.is_some() && imports::is_separated(configuration, left, right)
        };

        let offset = match (previous, next, &import) {
            (_, Some((next, range)), Some(import)) if !is_separated(import, next) => range.start,

            (Some((previous, range)), _, Some(import)) => {
                if is_separated(previous, import) {
                    replacement.insert_str(0, ending);
                }

                line_after(self.source, range.end)
            }

            (Some(_), _, None) => self.end,

            (None, Some((_, range)), _) => {
                replacement.push_str(ending);

                range.start
            }

            (None, None, _) => {
                if !self.source[self.end..].trim().is_empty() {
                    replacement.push_str(ending);
                }

                self.end
            }
        };

        Ok(Edit {
            range: offset..offset,
            expected: String::new(),
            replacement,
        })
    }
}

fn detached(source: &str, start: usize, statement: usize) -> usize {
    source[start..statement]
        .rmatch_indices('\n')
        .map(|(index, _)| start + index + 1)
        .find(|line| source[*line..].starts_with(['\n', '\r']))
        .map_or(start, |blank| line_after(source, blank))
}

fn line_after(source: &str, position: usize) -> usize {
    source[position..]
        .find('\n')
        .map_or(source.len(), |found| position + found + 1)
}

/// Plan an import insertion before a completion without requiring a complete document.
///
/// # Errors
/// Returns an invalid completion offset.
pub fn insertion(source: &str, before: usize) -> Result<Option<Insertion<'_>>, Error> {
    if !source.is_char_boundary(before) {
        return Err(Error::input(before..before, "Invalid completion offset."));
    }

    let prefix = syntax::prefix(source);
    let tree = vermis::parse(&source.as_bytes()[prefix..]);

    let Ok(directives) = directives::collect(&tree) else {
        return Ok(None);
    };

    let NodeKind::Root { block, .. } = tree.node(tree.root).kind else {
        return Ok(None);
    };

    let NodeKind::Block {
        statements: entries,
    } = &tree.node(block).kind
    else {
        return Ok(None);
    };

    let entries = tree.list(entries);
    let imports = Imports::new(&tree);
    let ranges = statements::ranges(&tree, entries);

    let start = prefix
        + ranges
            .first()
            .map_or(tree.source.len(), |range| range.start);

    if start > before {
        return Ok(None);
    }

    let mut end = start;
    let mut found = Vec::new();

    for (entry, range) in entries.iter().zip(&ranges) {
        if prefix + range.end > before || directives.boundary(&tree, entry.node).is_some() {
            break;
        }

        let Some(import) = imports.declaration(&tree, entry.node, &directives) else {
            break;
        };

        let span = tree.node(entry.node).span;

        found.push((
            import,
            detached(source, prefix + range.start, prefix + span.start)..prefix + span.end,
        ));

        end = prefix + range.end;
    }

    let line = if found.is_empty() {
        entries.first().map_or(start, |entry| {
            detached(source, start, prefix + tree.node(entry.node).span.start)
        })
    } else {
        found
            .last()
            .map_or(end, |(_, range)| line_after(source, range.end))
    };

    if directives.policies.iter().any(|directive| {
        directive.kind != Kind::Global
            && directive.scope.start + prefix <= start
            && start < directive.scope.end + prefix
    }) {
        return Ok(None);
    }

    if engine::parse(&source.as_bytes()[start..end]).is_err() {
        return Ok(None);
    }

    let arguments = imports
        .bindings
        .locals
        .iter()
        .filter_map(|binding| {
            let statement = tree.node(binding.statement).span;

            if binding.is_assigned
                || statement.start + prefix < start
                || statement.end + prefix > end
            {
                return None;
            }

            let NodeKind::Call { callee, arguments } = tree.node(binding.value?).kind else {
                return None;
            };

            if !imports.bindings.is_global(&tree, callee, "require") {
                return None;
            }

            let NodeKind::Arguments { values, .. } = &tree.node(arguments).kind else {
                return None;
            };

            let [value] = tree.list(values) else {
                return None;
            };

            let span = tree.node(value.node).span;

            Some((
                span.start + prefix..span.end + prefix,
                source.get(
                    prefix + tree.node(binding.declaration).span.start
                        ..prefix + tree.node(binding.declaration).span.end,
                )?,
            ))
        })
        .collect();

    let values = imports
        .bindings
        .locals
        .into_iter()
        .map(|binding| binding.name)
        .chain(
            imports
                .bindings
                .globals
                .into_iter()
                .filter(|(_, global)| !global.writes.is_empty())
                .map(|(name, _)| name),
        )
        .collect();

    let types = imports
        .bindings
        .types
        .into_iter()
        .map(|binding| binding.name)
        .collect();

    Ok(Some(Insertion {
        range: start..end,
        source,
        tree,
        arguments,
        values,
        types,
        used: OnceCell::new(),
        imports: found,
        end: line,
    }))
}
