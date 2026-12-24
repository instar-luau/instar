use std::{
    fs,
    io::ErrorKind,
    path::{MAIN_SEPARATOR_STR, Path, PathBuf},
};

use clap::ValueEnum;
use eyre::{ContextCompat as _, Result, WrapErr as _, bail};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, TableLike, Value, value};

use crate::{output::relative, replacement::replace};

const ADDRESS: &str = "https://instar-luau.github.io/instar/schema.json";

const PATTERN: &str = "**/instar.toml";

const LIMITS: &[&str] = &["exclude", "root", "keys"];

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum Tool {
    Tombi,

    Taplo,
}

impl Tool {
    fn files(self) -> &'static [&'static str] {
        match self {
            Self::Tombi => &[
                ".tombi.toml",
                "tombi.toml",
                ".config/tombi.toml",
                "pyproject.toml",
            ],

            Self::Taplo => &[".taplo.toml", "taplo.toml"],
        }
    }

    fn field(self) -> &'static str {
        match self {
            Self::Tombi => "schemas",
            Self::Taplo => "rule",
        }
    }
}

pub(crate) struct Association {
    path: PathBuf,
    before: Option<String>,
    after: String,
}

impl Association {
    pub(crate) fn new(root: &Path, tool: Tool, schema: Option<&Path>) -> Result<Self> {
        let (path, before, mut document) = find(root, tool)?;
        let unreadable = || format!("Could not add the schema to `{}`.", path.display());

        let address = match schema {
            Some(schema) => relative(root, schema)
                .to_str()
                .wrap_err("The path of the schema is not valid UTF-8.")?
                .replace(MAIN_SEPARATOR_STR, "/"),

            None => ADDRESS.to_owned(),
        };

        let settings = if path.ends_with("pyproject.toml") {
            tombi(&mut document)
                .and_then(Item::as_table_like_mut)
                .wrap_err("`tool.tombi` must be a table.")
                .wrap_err_with(unreadable)?
        } else {
            document.as_table_mut()
        };

        let entries = settings
            .entry(tool.field())
            .or_insert_with(|| Item::ArrayOfTables(toml_edit::ArrayOfTables::new()));

        configure(entries, tool, &address)
            .wrap_err_with(|| format!("`{}` has an unexpected value.", tool.field()))
            .wrap_err_with(unreadable)?;

        Ok(Self {
            after: document.to_string(),
            path,
            before,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn apply(&self) -> Result<()> {
        if self.before.as_ref() == Some(&self.after) {
            return Ok(());
        }

        replace(&self.path, self.before.as_deref(), &self.after)
            .wrap_err_with(|| format!("Could not write `{}`.", self.path.display()))
    }
}

fn find(root: &Path, tool: Tool) -> Result<(PathBuf, Option<String>, DocumentMut)> {
    for name in tool.files() {
        let path = root.join(name);
        let unreadable = || format!("Could not read `{}`.", path.display());

        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error).wrap_err_with(unreadable),
        };

        let mut document: DocumentMut = text.parse().wrap_err_with(unreadable)?;

        if *name == "pyproject.toml" && tombi(&mut document).is_none() {
            continue;
        }

        let path = path.canonicalize().wrap_err_with(unreadable)?;

        return Ok((path, Some(text), document));
    }

    Ok((root.join(tool.files()[0]), None, DocumentMut::new()))
}

fn tombi(document: &mut DocumentMut) -> Option<&mut Item> {
    document
        .get_mut("tool")?
        .get_mut("tombi")
        .filter(|tombi| !tombi.is_none())
}

fn configure(entries: &mut Item, tool: Tool, address: &str) -> Result<()> {
    match entries {
        Item::ArrayOfTables(entries) => {
            let found = entries.iter_mut().filter(|entry| is_ours(*entry));

            let found = match tool {
                Tool::Tombi => { found }.next(),
                Tool::Taplo => found.last(),
            };

            if let Some(entry) = found {
                return point(entry, tool, address);
            }

            let mut entry = Table::new();
            entry.insert("include", value(Array::from_iter([PATTERN])));
            point(&mut entry, tool, address)?;

            match tool {
                Tool::Tombi => entries.insert(0, entry),
                Tool::Taplo => entries.push(entry),
            }
        }

        Item::Value(Value::Array(entries)) => {
            let found = entries
                .iter_mut()
                .filter_map(Value::as_inline_table_mut)
                .filter(|entry| is_ours(*entry));

            let found = match tool {
                Tool::Tombi => { found }.next(),
                Tool::Taplo => found.last(),
            };

            if let Some(entry) = found {
                return point(entry, tool, address);
            }

            let mut entry = InlineTable::new();
            entry.insert("include", Array::from_iter([PATTERN]).into());
            point(&mut entry, tool, address)?;

            match tool {
                Tool::Tombi => entries.insert(0, entry),
                Tool::Taplo => entries.push(entry),
            }
        }

        _ => bail!("Expected an array of tables."),
    }

    Ok(())
}

fn is_ours(entry: &dyn TableLike) -> bool {
    let is_pattern = entry
        .get("include")
        .and_then(Item::as_array)
        .is_some_and(|include| {
            include.len() == 1 && include.get(0).and_then(Value::as_str) == Some(PATTERN)
        });

    is_pattern && !LIMITS.iter().any(|limit| entry.contains_key(limit))
}

fn point(entry: &mut dyn TableLike, tool: Tool, address: &str) -> Result<()> {
    let schema = match tool {
        Tool::Tombi => entry,

        Tool::Taplo => entry
            .entry("schema")
            .or_insert_with(|| value(InlineTable::new()))
            .as_table_like_mut()
            .wrap_err("`schema` must be a table.")?,
    };

    match schema.get_mut("path").and_then(Item::as_value_mut) {
        Some(path) => {
            let mut address = Value::from(address);
            address.decor_mut().clone_from(path.decor());
            *path = address;
        }

        None => {
            schema.insert("path", value(address));
        }
    }

    Ok(())
}
