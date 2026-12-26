use std::collections::BTreeMap;

use instar_syntax::Mode;
use regex::Regex;

use super::{Group, Rule};

/// How much a finding matters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Severity {
    /// Fails the command.
    Error,

    /// Counts toward the warning limit.
    Warning,

    /// Only informs.
    Information,

    /// Subtle suggestion in editors.
    Hint,
}

/// Rules that start out enabled.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Preset {
    /// No rules.
    None,

    /// Likely mistakes.
    #[default]
    Default,

    /// Every rule.
    All,
}

impl Preset {
    /// Returns whether the preset enables the rules of a group.
    #[must_use]
    pub fn includes(self, group: Group) -> bool {
        match self {
            Self::None => false,
            Self::Default => group == Group::Default,
            Self::All => true,
        }
    }
}

/// Which bindings [`Rule::UnusedVariable`] reports besides variables, functions, and classes.
#[derive(Clone, Debug, Default)]
pub struct Unused {
    /// Function parameters.
    pub parameters: bool,

    /// Variables of `for` loops.
    pub loop_variables: bool,

    /// Global functions that the file does not use.
    pub global_functions: bool,

    /// Names to skip instead of those that start with `_`.
    pub ignored: Option<Regex>,
}

/// Enabled rules and their settings.
#[derive(Clone, Debug)]
pub struct Options {
    severities: [Option<Severity>; Rule::ALL.len()],

    /// Type checking mode of files that do not choose one.
    pub mode: Mode,

    /// Bindings that [`Rule::UnusedVariable`] reports.
    pub unused: Unused,

    /// Whether [`Rule::PreferConst`] skips tables whose contents change.
    pub mutated_tables_stay_local: bool,

    /// Reasons for not using globals.
    pub restricted_globals: BTreeMap<String, String>,

    /// Reasons for not importing paths.
    pub restricted_paths: BTreeMap<String, String>,
}

impl Options {
    /// Enables the rules of a preset as warnings.
    #[must_use]
    pub fn new(preset: Preset) -> Self {
        let mut options = Self {
            severities: [None; Rule::ALL.len()],
            mode: Mode::NonStrict,
            unused: Unused::default(),
            mutated_tables_stay_local: false,
            restricted_globals: BTreeMap::new(),
            restricted_paths: BTreeMap::new(),
        };

        for rule in Rule::ALL {
            if preset.includes(rule.group()) {
                options.set(*rule, Some(Severity::Warning));
            }
        }

        options
    }

    /// Changes a rule's severity, or disables the rule.
    pub fn set(&mut self, rule: Rule, severity: Option<Severity>) {
        self.severities[rule as usize] = severity;
    }

    /// Returns a rule's severity if the rule is enabled.
    #[must_use]
    pub fn severity(&self, rule: Rule) -> Option<Severity> {
        self.severities[rule as usize]
    }

    /// Returns the names of the Luau warnings that enabled rules take from type checking.
    pub fn typed(&self) -> impl Iterator<Item = &'static str> {
        Rule::ALL
            .iter()
            .filter(|rule| rule.needs_types() && self.severity(**rule).is_some())
            .flat_map(|rule| rule.luau())
            .copied()
    }
}

impl Default for Options {
    fn default() -> Self {
        Self::new(Preset::default())
    }
}
