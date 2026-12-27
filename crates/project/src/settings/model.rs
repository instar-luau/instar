use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use instar_format::Indentation;

use super::{
    Flag,
    choice::Choice,
    layer::Layer,
    luau::Luau,
    rules::Selected,
    scalars::{Indent, Support},
};

/// Roblox APIs that scripts may use.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Security {
    /// Those of standard scripts.
    #[default]
    None,

    /// Those of local scripts.
    Local,

    /// Those of Studio plugins.
    Plugin,

    /// Those that only Roblox may use.
    Roblox,
}

/// Keyword that declares an import.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Binding {
    /// `local`.
    Local,

    /// `const`.
    Const,
}

impl Binding {
    /// Returns the keyword as code writes it.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Const => "const",
        }
    }
}

/// How an import refers to a module.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Require {
    /// Path in a string.
    String,

    /// Instance, such as `script.Parent.module`.
    Instance,
}

/// Names and types that exist without being declared.
#[derive(Clone, Debug, Default)]
pub struct Environment {
    /// Whether Roblox is supported, unless the project's instances decide.
    pub roblox: Option<bool>,

    /// Roblox APIs that scripts may use.
    pub security: Security,

    /// Extra names that count as declared.
    pub globals: Vec<String>,

    /// Luau declaration files in the order they load.
    pub definitions: Vec<PathBuf>,

    /// JSON documentation files. Later entries win.
    pub documentation: Vec<PathBuf>,
}

impl Environment {
    fn apply(&mut self, layer: &Layer, base: &Path) {
        if let Some(Support(security)) = layer.roblox {
            self.roblox = Some(security.is_some());
            self.security = security.unwrap_or_default();
        }

        for name in &layer.globals {
            add(&mut self.globals, name.clone());
        }

        for definition in &layer.definitions {
            let paths = if definition.is_documentation() {
                &mut self.documentation
            } else {
                &mut self.definitions
            };

            add(paths, base.join(&definition.0));
        }
    }
}

fn add<Item: PartialEq>(items: &mut Vec<Item>, item: Item) {
    if !items.contains(&item) {
        items.push(item);
    }
}

/// Settings that apply to the files of one folder.
#[derive(Clone, Debug)]
pub struct Settings {
    /// Layout of formatted code.
    pub format: instar_format::Options,

    /// Enabled lint rules. Its mode is the type checking mode of files that do not choose one.
    pub lint: instar_lint::Options,

    /// Names and types that exist without being declared.
    pub environment: Environment,

    /// Luau flags by name.
    pub flags: BTreeMap<String, Flag>,

    /// Whether type errors are reported.
    pub has_type_errors: bool,

    pub(crate) binding: Option<Binding>,
    pub(crate) require: Option<Require>,
    pub(crate) aliases: BTreeMap<String, PathBuf>,
    pub(crate) sourcemaps: Option<Vec<PathBuf>>,
}

impl Settings {
    pub(crate) fn new<'layer>(
        luau: impl Iterator<Item = (&'layer Path, &'layer Luau)>,
        layers: impl Iterator<Item = (&'layer Path, &'layer Layer)>,
    ) -> Self {
        let mut format = instar_format::Options::default();
        let mut selected = Selected::default();
        let mut environment = Environment::default();
        let mut flags = BTreeMap::new();
        let mut binding = None;
        let mut require = None;
        let mut has_type_errors = true;
        let mut aliases = BTreeMap::new();
        let mut sourcemaps = None;

        for (directory, luau) in luau {
            if let Some(Choice(mode)) = luau.mode {
                selected.options.mode = mode;
            }

            has_type_errors = luau.has_type_errors.unwrap_or(has_type_errors);

            for name in &luau.globals {
                add(&mut environment.globals, name.clone());
            }

            luau.aliases.apply(directory, &mut aliases);
        }

        for (base, layer) in layers {
            if let Some(Choice(mode)) = layer.check.mode {
                selected.options.mode = mode;
            }

            layout(&mut format, layer);
            selected.apply(&layer.lint);
            environment.apply(layer, base);

            if let Some(Choice(changed)) = layer.imports.binding {
                binding = Some(changed);
            }

            if let Some(Choice(changed)) = layer.imports.require {
                require = Some(changed);
            }

            if let Some(paths) = &layer.sourcemaps {
                sourcemaps = Some(paths.iter().map(|path| base.join(path)).collect());
            }

            flags.extend(layer.flags.iter().map(|(name, flag)| (name.clone(), *flag)));
        }

        Self {
            format,
            lint: selected.finish(),
            environment,
            flags,
            has_type_errors,
            binding,
            require,
            aliases,
            sourcemaps,
        }
    }
}

fn layout(options: &mut instar_format::Options, layer: &Layer) {
    let format = &layer.format;
    let imports = &layer.imports;
    options.width = format.width.unwrap_or(options.width);

    if let Some(Indent(width)) = format.indent {
        options.indentation = if width.is_some() {
            Indentation::Spaces
        } else {
            Indentation::Tabs
        };

        options.indent_width =
            width.unwrap_or_else(|| instar_format::Options::default().indent_width);
    }

    if let Some(Choice(quotes)) = format.quotes {
        options.quotes = quotes;
    }

    if let Some(Choice(line_ending)) = format.line_ending {
        options.line_ending = line_ending;
    }

    if let Some(Choice(order)) = imports.order {
        options.order = order;
    }

    if let Some(Choice(blank_lines)) = imports.blank_lines {
        options.blank_lines = blank_lines;
    }

    if let Some(groups) = &imports.groups {
        options.groups.clone_from(&groups.0);
    }
}
