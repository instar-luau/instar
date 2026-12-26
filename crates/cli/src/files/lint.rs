use std::{borrow::Cow, path::Path, sync::Arc};

use eyre::Result;
use instar_assets::{Library, Names};
use instar_lint::{Options, Rule, repair};
use instar_project::Project;
use instar_syntax::File;

use super::Change;

use crate::{arguments::Lint, finding::Finding};

pub(crate) fn lint(
    project: &Project,
    library: &Library,
    path: &Path,
    arguments: &Lint,
) -> Result<(Vec<Finding>, Option<Change>)> {
    let settings = project.settings(path)?;
    let options = only(&settings.lint, &arguments.rules);
    let should_fix = arguments.should_fix;
    let names = library.names(project, path)?;
    let original = project.file(path)?;

    let file = if should_fix {
        repair(&original, &options, &names.symbols)
    } else {
        original.clone()
    };

    let found = check(&file, path, &options, &names);

    let mut findings = match found {
        Ok(found) => found
            .into_iter()
            .filter_map(|finding| Finding::warning(&file, path, &options, finding))
            .collect(),

        Err(mistakes) => mistakes,
    };

    let problems = names.problems.iter().cloned();
    findings.extend(problems.map(|problem| Finding::problem(project, problem)));

    let change = should_fix.then(|| Change {
        path: path.to_owned(),
        before: Arc::clone(original.text()),
        after: file.text().to_string(),
    });

    Ok((findings, change))
}

fn only<'options>(options: &'options Options, rules: &[Rule]) -> Cow<'options, Options> {
    if rules.is_empty() {
        return Cow::Borrowed(options);
    }

    let mut options = options.clone();

    for rule in Rule::ALL {
        let severity = options
            .severity(*rule)
            .unwrap_or(instar_lint::Severity::Warning);

        options.set(*rule, rules.contains(rule).then_some(severity));
    }

    Cow::Owned(options)
}

fn check(
    file: &File,
    path: &Path,
    options: &Options,
    names: &Names,
) -> std::result::Result<Vec<instar_lint::Finding>, Vec<Finding>> {
    let mistakes = Finding::syntax(file, path);

    if !mistakes.is_empty() {
        return Err(mistakes);
    }

    instar_lint::check(file, options, &names.symbols)
        .map_err(|error| vec![Finding::mistake(file, path, "lint", error)])
}
