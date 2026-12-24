use std::{
    io::{self, Write as _},
    path::PathBuf,
};

use eyre::{Result, WrapErr as _};
use instar_project::Project;

use super::{Terminal, diagnostics::draw, json::json, preview::preview, relative};
use crate::{arguments::Operation, files::Report};

pub(crate) fn publish(
    terminal: &Terminal,
    operation: &Operation,
    project: &Project,
    report: &Report,
    stdin: Option<&PathBuf>,
) -> Result<()> {
    if operation.should_print_json() {
        json(terminal, project.root(), &report.findings)?;
    } else {
        draw(terminal, project.root(), &report.findings)?;
    }

    let mut output = io::stdout().lock();

    for change in &report.changes {
        let name = relative(project.root(), &change.path).display();

        if operation.should_list() {
            if change.is_effective() {
                terminal.print(format_args!(
                    "{}  {name}",
                    console::style("Needs formatting").for_stderr().yellow()
                ));
            }
        } else if operation.should_preview() {
            let settings = project.settings(&change.path)?;

            preview(
                &mut output,
                &name.to_string(),
                &change.before,
                &change.after,
                settings.format.indent_width.get(),
            )
            .wrap_err("Could not write the preview to stdout.")?;
        } else if stdin == Some(&change.path) {
            output
                .write_all(change.after.as_bytes())
                .wrap_err("Could not write code to stdout.")?;
        }
    }

    output.flush().wrap_err("Could not write to stdout.")
}
