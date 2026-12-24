use std::{env, fmt::Display, path::Path, time::Instant};

use clap::{
    ColorChoice,
    builder::styling::{AnsiColor, Styles},
};

use console::Term;
use indicatif::ProgressBar;

use crate::arguments::Arguments;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Detail {
    Quiet,
    Normal,
    Verbose,
    Debug,
}

#[derive(Clone)]
pub(crate) struct Terminal {
    detail: Detail,

    is_interactive: bool,

    pub(crate) bar: ProgressBar,
}

impl Terminal {
    pub(crate) fn new(arguments: &Arguments) -> Self {
        let has_colors = match arguments.color {
            ColorChoice::Always => Some(true),
            ColorChoice::Never => Some(false),
            ColorChoice::Auto => None,
        };

        if let Some(has_colors) = has_colors {
            console::set_colors_enabled(has_colors);
            console::set_colors_enabled_stderr(has_colors);
        }

        let detail = if arguments.is_quiet {
            Detail::Quiet
        } else if arguments.is_debug {
            Detail::Debug
        } else if arguments.is_verbose {
            Detail::Verbose
        } else {
            Detail::Normal
        };

        let is_interactive =
            Term::stderr().is_term() && env::var_os("TERM").is_none_or(|name| name != "dumb");

        Self {
            detail,
            is_interactive,

            bar: if is_interactive && detail != Detail::Quiet {
                ProgressBar::new_spinner()
            } else {
                ProgressBar::hidden()
            },
        }
    }

    pub(crate) fn is_interactive(&self) -> bool {
        self.is_interactive
    }

    pub(crate) fn is_debugging(&self) -> bool {
        self.detail == Detail::Debug
    }

    pub(crate) fn ellipsis(&self) -> &'static str {
        if self.is_interactive { "…" } else { "..." }
    }

    pub(crate) fn separator(&self) -> &'static str {
        if self.is_interactive { " · " } else { "; " }
    }

    pub(crate) fn print(&self, line: impl Display) {
        self.bar.suspend(|| eprintln!("{line}"));
    }

    pub(crate) fn tell(&self, line: impl Display) {
        if self.detail > Detail::Quiet {
            self.print(line);
        }
    }

    pub(crate) fn detail(&self, label: &str, value: impl Display) {
        if self.detail >= Detail::Verbose {
            self.print(format_args!(
                "{}  {value}",
                console::style(label).for_stderr().cyan().bold()
            ));
        }
    }

    pub(crate) fn file(&self, action: &str, root: &Path, path: &Path) {
        self.detail(action, relative(root, path).display());
    }

    pub(crate) fn watching(&self) {
        self.tell(format_args!(
            "\n{}{}",
            console::style("Watching for changes")
                .for_stderr()
                .cyan()
                .bold(),
            self.ellipsis()
        ));
    }

    pub(crate) fn interrupted(&self, message: &str) {
        self.bar.finish_and_clear();
        self.tell(console::style(message).for_stderr().yellow().bold());
    }

    pub(crate) fn finished(&self, action: &str, object: impl Display, started: Instant) {
        self.tell(format_args!(
            "{} {object} in {:.2}s",
            console::style(action).for_stderr().green().bold(),
            started.elapsed().as_secs_f64()
        ));
    }
}

pub(crate) fn relative<'path>(root: &Path, path: &'path Path) -> &'path Path {
    path.strip_prefix(root).unwrap_or(path)
}

pub(crate) fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

pub(crate) fn styles() -> Styles {
    Styles::styled()
        .header(AnsiColor::Cyan.on_default().bold())
        .usage(AnsiColor::Cyan.on_default().bold())
        .literal(AnsiColor::Green.on_default().bold())
        .error(AnsiColor::Red.on_default().bold())
        .valid(AnsiColor::Green.on_default())
        .invalid(AnsiColor::Yellow.on_default())
}
