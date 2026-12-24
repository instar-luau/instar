use std::{
    env,
    num::NonZeroUsize,
    path::{Path, PathBuf},
};

use clap::{
    ColorChoice, CommandFactory as _, Error, FromArgMatches as _, Parser, Subcommand,
    error::ErrorKind,
};

use instar_lint::Rule;
use serde_json::json;

use super::{
    assets::{Target, Tool},
    output,
};

#[derive(Parser)]
#[command(
    name = "instar",
    version,
    about = "Luau language server, type checker, formatter, and linter",
    styles = output::styles()
)]
pub(crate) struct Arguments {
    #[arg(
        id = "verbose",
        long = "verbose",
        global = true,
        help = "Show project root, workers, and files",
        conflicts_with = "quiet"
    )]
    pub(crate) is_verbose: bool,

    #[arg(
        id = "debug",
        long = "debug",
        global = true,
        help = "Include verbose output and debug logs",
        conflicts_with = "quiet"
    )]
    pub(crate) is_debug: bool,

    #[arg(
        id = "quiet",
        long = "quiet",
        global = true,
        help = "Hide progress and summaries"
    )]
    pub(crate) is_quiet: bool,

    #[arg(
        long,
        global = true,
        value_enum,
        value_name = "WHEN",
        default_value_t,
        hide_default_value = true,
        help = "Control terminal colors"
    )]
    pub(crate) color: ColorChoice,

    #[command(subcommand)]
    pub(crate) command: Command,
}

impl Arguments {
    pub(crate) fn parse() -> Self {
        let mut command = Self::command().color(color());

        command
            .try_get_matches_from_mut(env::args_os())
            .and_then(|matches| Self::from_arg_matches(&matches))
            .and_then(|arguments| {
                arguments.command.validate()?;

                Ok(arguments)
            })
            .unwrap_or_else(|error| error.format(&mut command).exit())
    }
}

fn color() -> ColorChoice {
    let mut choice = None;
    let mut arguments = env::args().take_while(|argument| argument != "--");

    while let Some(argument) = arguments.next() {
        if argument == "--color" {
            choice = arguments.next();
        } else if let Some(value) = argument.strip_prefix("--color=") {
            choice = Some(value.to_owned());
        }
    }

    choice
        .and_then(|choice| choice.parse().ok())
        .unwrap_or_default()
}

#[derive(Subcommand)]
pub(crate) enum Command {
    #[command(flatten)]
    Files(Box<Operation>),

    #[command(about = "Show the settings of a file and where they come from")]
    Settings(Settings),

    #[command(about = "Manage schemas, declarations, and cached assets")]
    Assets(Assets),

    #[command(about = "Run the language server over stdio")]
    Server,
}

impl Command {
    fn validate(&self) -> Result<(), Error> {
        let message = match self {
            Self::Assets(assets)
                if assets.associate.is_some()
                    && !assets.targets.is_empty()
                    && !assets.targets.contains(&Target::Schema) =>
            {
                "`--associate` needs the schema. Add `schema` to the targets."
            }

            Self::Settings(_) | Self::Assets(_) | Self::Server => return Ok(()),

            Self::Files(operation) => {
                let options = operation.options();

                match options
                    .inputs
                    .iter()
                    .filter(|input| is_stdin(input))
                    .count()
                {
                    0 if options.stdin_filepath.is_some() => {
                        "`--stdin-filepath` needs stdin. Add `-` to the inputs."
                    }

                    1 if options.should_watch => "`--watch` cannot read stdin. Pass files instead.",
                    0 | 1 => return Ok(()),
                    _ => "Stdin can only be read once. Pass a single `-`.",
                }
            }
        };

        Err(Error::raw(ErrorKind::ArgumentConflict, message))
    }

    pub(crate) fn is_watching(&self) -> bool {
        matches!(self, Self::Files(operation) if operation.options().should_watch)
    }

    pub(crate) fn interrupted(&self) -> &'static str {
        match self {
            Self::Files(operation) if operation.options().should_watch => "Stopped watching.",

            Self::Files(operation) => match operation.as_ref() {
                Operation::Check(_) => "Check interrupted.",
                Operation::Format(_) => "Formatting interrupted.",
                Operation::Lint(_) => "Linting interrupted.",
            },

            Self::Assets(assets) if assets.should_generate => "Generation interrupted.",
            Self::Assets(assets) if assets.should_refresh => "Asset refresh interrupted.",
            Self::Assets(_) => "Schema association interrupted.",
            Self::Settings(_) => "Interrupted.",
            Self::Server => "Server interrupted.",
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum Operation {
    #[command(about = "Report syntax and type errors")]
    Check(Check),

    #[command(about = "Rewrite files or print formatted stdin")]
    Format(Format),

    #[command(about = "Report violations or apply safe fixes")]
    Lint(Lint),
}

impl Operation {
    pub(crate) fn options(&self) -> &Options {
        match self {
            Self::Check(check) => &check.options,
            Self::Format(format) => &format.options,
            Self::Lint(lint) => &lint.options,
        }
    }

    pub(crate) fn jobs(&self) -> Option<NonZeroUsize> {
        match self {
            Self::Check(_) => None,
            Self::Format(format) => format.jobs,
            Self::Lint(lint) => lint.jobs,
        }
    }

    pub(crate) fn should_print_json(&self) -> bool {
        match self {
            Self::Check(check) => check.should_print_json,
            Self::Format(_) => false,
            Self::Lint(lint) => lint.should_print_json,
        }
    }

    pub(crate) fn should_preview(&self) -> bool {
        match self {
            Self::Check(_) => false,
            Self::Format(format) => format.should_preview,
            Self::Lint(lint) => lint.should_preview,
        }
    }

    pub(crate) fn should_list(&self) -> bool {
        matches!(self, Self::Format(format) if format.should_check)
    }

    pub(crate) fn overrides(&self) -> Vec<String> {
        let options = self.options();
        let mut overrides = options.set.clone();

        let name = match self {
            Self::Check(_) => "check",
            Self::Format(_) => "format",
            Self::Lint(_) => "lint",
        };

        if !options.exclude.is_empty() {
            overrides.push(format!("{name}.exclude={}", json!(options.exclude)));
        }

        if let Self::Check(Check {
            mode: Some(mode), ..
        }) = self
        {
            overrides.push(format!("check.mode={}", json!(mode)));
        }

        overrides
    }
}

pub(crate) fn is_stdin(input: &Path) -> bool {
    input.as_os_str() == "-"
}

#[derive(clap::Args)]
pub(crate) struct Options {
    #[arg(
        value_name = "INPUT",
        help = "Files, folders, globs, or - for stdin (default: project root)"
    )]
    pub(crate) inputs: Vec<PathBuf>,

    #[arg(
        long,
        value_name = "PATH",
        help = "Resolve stdin imports and settings from this path"
    )]
    pub(crate) stdin_filepath: Option<PathBuf>,

    #[arg(id = "watch", long = "watch", help = "Rerun on file changes")]
    pub(crate) should_watch: bool,

    #[arg(
        long,
        value_name = "MILLISECONDS",
        default_value_t = 75,
        help = "Wait for changes to settle (0 disables the delay)",
        requires = "watch"
    )]
    pub(crate) debounce: u64,

    #[arg(long, value_name = "PATH", help = "Base folder for input paths")]
    pub(crate) root: Option<PathBuf>,

    #[arg(
        long,
        value_name = "PATH",
        help = "Replace instar.toml discovery. Repeat to layer files"
    )]
    pub(crate) configuration: Vec<PathBuf>,

    #[arg(
        long,
        value_name = "PATTERN",
        num_args = 1..,
        help = "Leave out more files, or bring back ignored ones with !"
    )]
    pub(crate) exclude: Vec<String>,

    #[arg(
        long,
        value_name = "FIELD=JSON",
        help = "Override a field with JSON. Repeatable"
    )]
    pub(crate) set: Vec<String>,
}

#[derive(clap::Args)]
pub(crate) struct Check {
    #[command(flatten)]
    pub(crate) options: Options,

    #[arg(
        long,
        value_name = "MODE",
        value_parser = ["strict", "nonstrict", "nocheck"],
        help = "Fallback mode for files without directives"
    )]
    pub(crate) mode: Option<String>,

    #[arg(
        id = "json",
        long = "json",
        help = "Print one JSON finding per line on stdout"
    )]
    pub(crate) should_print_json: bool,
}

#[derive(clap::Args)]
pub(crate) struct Format {
    #[command(flatten)]
    pub(crate) options: Options,

    #[arg(
        long,
        value_name = "COUNT",
        help = "Worker limit (default: available parallelism)"
    )]
    pub(crate) jobs: Option<NonZeroUsize>,

    #[arg(
        id = "check",
        long = "check",
        conflicts_with = "preview",
        help = "Fail on unformatted files without writing"
    )]
    pub(crate) should_check: bool,

    #[arg(
        id = "preview",
        long = "preview",
        help = "Print a unified diff without writing"
    )]
    pub(crate) should_preview: bool,
}

#[derive(clap::Args)]
pub(crate) struct Lint {
    #[command(flatten)]
    pub(crate) options: Options,

    #[arg(
        long,
        value_name = "COUNT",
        help = "Worker limit (default: available parallelism)"
    )]
    pub(crate) jobs: Option<NonZeroUsize>,

    #[arg(
        long = "rule",
        value_name = "RULE",
        num_args = 1..,
        value_parser = |name: &str| {
            Rule::named(name)
        },
        help = "Run only these rules"
    )]
    pub(crate) rules: Vec<Rule>,

    #[arg(
        id = "json",
        long = "json",
        help = "Print one JSON finding per line on stdout"
    )]
    pub(crate) should_print_json: bool,

    #[arg(long, value_name = "COUNT", help = "Fail above this warning count")]
    pub(crate) warning_limit: Option<usize>,

    #[arg(
        id = "corrections",
        long = "fix",
        help = "Apply safe fixes in place or print corrected stdin"
    )]
    pub(crate) should_fix: bool,

    #[arg(
        id = "preview",
        long = "preview",
        requires = "corrections",
        help = "Preview --fix as a unified diff without writing"
    )]
    pub(crate) should_preview: bool,
}

#[derive(clap::Args)]
pub(crate) struct Settings {
    #[arg(
        value_name = "FILE",
        default_value = ".",
        help = "File or folder to explain"
    )]
    pub(crate) input: PathBuf,

    #[arg(long, value_name = "PATH", help = "Base folder of the project")]
    pub(crate) root: Option<PathBuf>,

    #[arg(
        long,
        value_name = "PATH",
        help = "Replace instar.toml discovery. Repeat to layer files"
    )]
    pub(crate) configuration: Vec<PathBuf>,

    #[arg(
        long,
        value_name = "FIELD=JSON",
        help = "Override a field with JSON. Repeatable"
    )]
    pub(crate) set: Vec<String>,
}

#[derive(clap::Args)]
#[command(group(
    clap::ArgGroup::new("action")
        .required(true)
        .multiple(true)
        .args(["generate", "refresh", "associate"])
))]
pub(crate) struct Assets {
    #[arg(
        id = "generate",
        long = "generate",
        requires = "output",
        help = "Generate local assets"
    )]
    pub(crate) should_generate: bool,

    #[arg(
        id = "refresh",
        long = "refresh",
        conflicts_with_all = ["generate", "targets", "output", "root", "associate"],
        help = "Redownload published declarations and documentation"
    )]
    pub(crate) should_refresh: bool,

    #[arg(
        value_name = "TARGET",
        requires = "generate",
        help = "What to generate (default: everything)"
    )]
    pub(crate) targets: Vec<Target>,

    #[arg(
        long,
        value_name = "FOLDER",
        requires = "generate",
        help = "Folder for generated files"
    )]
    pub(crate) output: Option<PathBuf>,

    #[arg(
        long,
        value_name = "PATH",
        help = "Base folder for output and TOML settings"
    )]
    pub(crate) root: Option<PathBuf>,

    #[arg(
        long,
        value_enum,
        value_name = "TOOL",
        help = "Configure Tombi or Taplo to validate instar.toml"
    )]
    pub(crate) associate: Option<Tool>,
}
