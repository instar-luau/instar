use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::{
    Error, Project, Purpose,
    settings::{Choice, assigned, name, schema},
    verdict::Verdict,
};

const SECTIONS: [&str; 5] = ["check", "lint", "format", "imports", "flags"];

const LISTS: [&str; 3] = ["exclude", "globals", "definitions"];

/// Where a setting comes from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Cause {
    /// It is not set.
    Default,

    /// File that contains it, or that it follows from.
    File(PathBuf),

    /// The command line or editor.
    Launch,

    /// A comment in the file itself.
    Comment,

    /// How the project's code looks.
    Code,
}

/// Value of a setting.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    /// Name with dots between tables, such as `format.width`.
    pub name: String,

    /// Value as TOML.
    pub value: String,

    /// What set it.
    pub cause: Cause,
}

/// Reason for leaving a file out.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Exclusion {
    /// What the file is left out of.
    pub purposes: Vec<Purpose>,

    /// Pattern that covers the file or a folder around it.
    pub pattern: String,

    /// What the pattern is from.
    pub cause: Cause,
}

/// Settings for a file or folder, and where they come from.
#[derive(Clone, Debug, Default)]
pub struct Explanation {
    /// Every setting. Those that add up have an entry for each cause.
    pub entries: Vec<Entry>,

    /// Everything that leaves the file out.
    pub exclusions: Vec<Exclusion>,
}

impl Explanation {
    fn set(&mut self, name: &str, value: &Value, cause: Cause) {
        let value = toml::Value::try_from(value)
            .map_or_else(|_| value.to_string(), |value| value.to_string());

        let entry = Entry {
            name: name.to_owned(),
            value,
            cause,
        };

        let is_list = LISTS.contains(&name.rsplit('.').next().unwrap_or(name));

        match self.entries.iter_mut().find(|other| other.name == name) {
            Some(other) if !is_list => *other = entry,
            _ => self.entries.push(entry),
        }
    }

    fn merge(&mut self, table: &Map<String, Value>, cause: &Cause) {
        for (name, value) in table {
            match value {
                Value::Object(fields) if SECTIONS.contains(&name.as_str()) => {
                    for (field, value) in fields {
                        self.set(&format!("{name}.{field}"), value, cause.clone());
                    }
                }

                _ => self.set(name, value, cause.clone()),
            }
        }
    }

    fn is_set(&self, name: &str) -> bool {
        self.entries.iter().any(|entry| entry.name == name)
    }
}

pub(crate) fn explain(project: &Project, path: &Path) -> Result<Explanation, Error> {
    let found = project.disk().find(path)?.ok_or_else(|| Error::Path {
        path: path.to_owned(),
        reason: "This does not exist.",
    })?;

    let path = found.path.as_path();

    let directory = if found.is_directory {
        path
    } else {
        path.parent().unwrap_or(path)
    };

    let mut explanation = Explanation::default();
    defaults(&mut explanation);

    for (path, luau) in project.levels().luau_files(project.disk(), directory)? {
        let cause = Cause::File(path);

        if let Some(Choice(mode)) = luau.mode {
            explanation.set("check.mode", &name(mode).into(), cause.clone());
        }

        if !luau.globals.is_empty() {
            explanation.set("globals", &json!(luau.globals), cause);
        }
    }

    for path in project.levels().main_files(project.disk(), directory)? {
        if let Ok(table) = toml::from_str(&project.contents(&path)?) {
            explanation.merge(&table, &Cause::File(path));
        }
    }

    for assignment in project.levels().overrides() {
        if let Ok(Value::Object(table)) = assigned(assignment) {
            explanation.merge(&table, &Cause::Launch);
        }
    }

    infer(project, path, found.is_directory, &mut explanation)?;

    explanation.entries.sort_by(|left, right| {
        let key = |entry: &Entry| (entry.name.contains('.'), entry.name.clone());

        key(left).cmp(&key(right))
    });

    explanation.exclusions = exclusions(project, path, found.is_directory)?;

    Ok(explanation)
}

fn defaults(explanation: &mut Explanation) {
    let schema = schema().to_value();

    let properties = |schema: &Value| {
        schema
            .get("properties")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    };

    for (section, field) in properties(&schema) {
        let target = ["/allOf/0/$ref", "/$ref"]
            .into_iter()
            .find_map(|pointer| field.pointer(pointer)?.as_str()?.strip_prefix('#'))
            .and_then(|pointer| schema.pointer(pointer))
            .unwrap_or(&field);

        for (name, field) in properties(target) {
            if let Some(value) = field.get("default") {
                explanation.set(&format!("{section}.{name}"), value, Cause::Default);
            }
        }
    }
}

fn infer(
    project: &Project,
    path: &Path,
    is_directory: bool,
    explanation: &mut Explanation,
) -> Result<(), Error> {
    if !is_directory && let Some(mode) = project.file(path)?.mode() {
        explanation.set("check.mode", &name(mode).into(), Cause::Comment);
    }

    if !explanation.is_set("roblox") {
        let project = project.covering(path)?;
        let is_roblox = project.is_some().into();

        explanation.set(
            "roblox",
            &is_roblox,
            project.map_or(Cause::Default, Cause::File),
        );
    }

    let inferred = if is_directory {
        project.whole()?.inferred()
    } else {
        project.inferred(path)?
    };

    let style = inferred.style();

    for (field, value, has_evidence) in [
        (
            "imports.binding",
            name(style.binding),
            inferred.binding.is_some(),
        ),
        (
            "imports.require",
            name(style.require),
            inferred.require.is_some(),
        ),
    ] {
        if !explanation.is_set(field) {
            let cause = if has_evidence {
                Cause::Code
            } else {
                Cause::Default
            };

            explanation.set(field, &value.into(), cause);
        }
    }

    Ok(())
}

fn exclusions(project: &Project, path: &Path, is_directory: bool) -> Result<Vec<Exclusion>, Error> {
    const PURPOSES: [Purpose; 4] = [
        Purpose::Check,
        Purpose::Lint,
        Purpose::Format,
        Purpose::Import,
    ];

    let disk = project.disk();
    let levels = project.levels();

    let mut steps: Vec<_> = path
        .ancestors()
        .take_while(|step| step.starts_with(disk.root()) && *step != disk.root())
        .collect();

    if !path.starts_with(disk.root()) {
        steps.push(path);
    }

    let mut shared: Option<(String, Cause)> = None;
    let mut special: [Option<Option<(String, Cause)>>; 4] = [None, None, None, None];

    for step in steps.into_iter().rev() {
        let is_directory = is_directory || step != path;
        let parent = step.parent().unwrap_or(step);
        let selections = levels.selections(disk, parent)?;

        if let Some(verdict) = selections.shared(step, is_directory) {
            shared = reason(verdict);
        } else if shared.is_none() && path.starts_with(disk.root()) {
            let folder = levels.ignores().folder(disk, parent)?;

            shared = levels
                .ignores()
                .decide(disk, folder.as_deref(), step, is_directory)
                .and_then(reason);
        }

        for (purpose, special) in PURPOSES.into_iter().zip(&mut special) {
            if let Some(verdict) = selections.special(purpose, step, is_directory) {
                *special = Some(reason(verdict));
            }
        }
    }

    let mut exclusions: Vec<Exclusion> = Vec::new();

    for (purpose, special) in PURPOSES.into_iter().zip(special) {
        let inherited = shared.clone().filter(|_| purpose != Purpose::Import);

        let Some((pattern, cause)) = special.unwrap_or(inherited) else {
            continue;
        };

        match exclusions
            .iter_mut()
            .find(|other| other.pattern == pattern && other.cause == cause)
        {
            Some(other) => other.purposes.push(purpose),

            None => exclusions.push(Exclusion {
                purposes: vec![purpose],
                pattern,
                cause,
            }),
        }
    }

    Ok(exclusions)
}

fn reason(verdict: Verdict<'_>) -> Option<(String, Cause)> {
    verdict.is_ignored.then(|| {
        let cause = verdict
            .file
            .map_or(Cause::Launch, |file| Cause::File(file.to_owned()));

        (verdict.pattern.to_owned(), cause)
    })
}
