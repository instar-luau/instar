use std::{
    fmt,
    io::{self, Write as _},
    path::Path,
    sync::Arc,
};

use console::Term;
use eyre::{Result, WrapErr as _};

use miette::{
    Diagnostic, GraphicalReportHandler, GraphicalTheme, LabeledSpan, MietteDiagnostic, ThemeStyles,
};

use rayon::iter::ParallelIterator as _;
use rayon::slice::ParallelSlice as _;

use super::{Terminal, highlighting::Painter, relative, source::Source};
use crate::finding::{Finding, Severity};

#[derive(Debug, Diagnostic)]
#[diagnostic(forward(diagnostic))]
struct View {
    diagnostic: MietteDiagnostic,

    #[source_code]
    source: Option<Arc<Source>>,
}

impl fmt::Display for View {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.diagnostic.fmt(formatter)
    }
}

impl std::error::Error for View {}

pub(crate) fn draw(terminal: &Terminal, root: &Path, findings: &[Finding]) -> Result<()> {
    let drawings: Vec<_> = findings
        .par_chunk_by(|left, right| left.path() == right.path())
        .map(|findings| file(terminal, root, findings))
        .collect::<Result<_>>()?;

    terminal
        .bar
        .suspend(|| {
            let mut output = io::stderr().lock();

            drawings
                .iter()
                .try_for_each(|drawing| output.write_all(drawing.as_bytes()))
        })
        .wrap_err("Could not write findings to stderr.")
}

pub(crate) fn failure(terminal: &Terminal, finding: &Finding) {
    if draw(terminal, Path::new(""), std::slice::from_ref(finding)).is_err() {
        terminal.print(&finding.message);
    }
}

fn file(terminal: &Terminal, root: &Path, findings: &[Finding]) -> Result<String> {
    let mut output = String::new();
    let mut previous: Option<Arc<Source>> = None;

    for finding in findings {
        let source = finding.place.as_ref().map(|place| {
            previous
                .take_if(|source| source.has_text(&place.text))
                .unwrap_or_else(|| {
                    let name = relative(root, &place.path).display().to_string();

                    Arc::new(Source::new(name, Arc::clone(&place.text)))
                })
        });

        let mut diagnostic = MietteDiagnostic::new(&finding.message);
        diagnostic.code.clone_from(&finding.code);

        diagnostic.severity = Some(match finding.severity {
            Severity::Failure | Severity::Error => miette::Severity::Error,
            Severity::Warning => miette::Severity::Warning,
            Severity::Information | Severity::Hint => miette::Severity::Advice,
        });

        diagnostic.labels = finding.place.as_ref().map(|place| {
            vec![LabeledSpan::new_primary_with_span(
                None,
                place.range.clone(),
            )]
        });

        handler(terminal, finding.severity, source.clone())
            .render_report(
                &mut output,
                &View {
                    diagnostic,
                    source: source.clone(),
                },
            )
            .wrap_err_with(|| format!("Could not draw a finding: {}", finding.message))?;

        previous = source;
    }

    Ok(output)
}

fn handler(
    terminal: &Terminal,
    severity: Severity,
    source: Option<Arc<Source>>,
) -> GraphicalReportHandler {
    let has_colors = console::colors_enabled_stderr();

    let mut theme = match (terminal.is_interactive(), has_colors) {
        (true, true) => GraphicalTheme::unicode(),
        (true, false) => GraphicalTheme::unicode_nocolor(),
        (false, true) => GraphicalTheme::ascii(),
        (false, false) => GraphicalTheme::none(),
    };

    "error:".clone_into(&mut theme.characters.error);
    "warning:".clone_into(&mut theme.characters.warning);

    if severity == Severity::Hint {
        "help:"
    } else {
        "note:"
    }
    .clone_into(&mut theme.characters.advice);

    theme.styles.link = ThemeStyles::none().link;

    let handler = GraphicalReportHandler::new_themed(theme)
        .with_width(usize::from(Term::stderr().size().1).max(20))
        .with_links(false)
        .with_wrap_lines(false);

    if has_colors {
        handler.with_syntax_highlighting(Painter(source))
    } else {
        handler.without_syntax_highlighting()
    }
}
