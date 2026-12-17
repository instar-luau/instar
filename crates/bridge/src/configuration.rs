use std::collections::BTreeMap;

use crate::{flags::Flag, instances::Location};

/// Effective settings for one module.
#[derive(Clone, Debug)]
pub struct Configuration {
    /// Fallback when the source has no mode directive.
    pub mode: Mode,

    /// Extra names accepted as globals.
    pub globals: Vec<String>,

    /// Host declaration key; `None` uses builtins alone.
    pub environment: Option<String>,

    /// Must agree across all live frontends.
    pub flags: BTreeMap<String, Flag>,

    /// Check the source in each instance context.
    pub locations: Vec<Location>,

    /// False suppresses type errors but keeps syntax errors.
    pub should_report_type_errors: bool,
}

impl Default for Configuration {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            globals: Vec::new(),
            environment: None,
            flags: BTreeMap::new(),
            locations: Vec::new(),
            should_report_type_errors: true,
        }
    }
}

/// Fallback checking policy for unannotated code.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum Mode {
    /// Parse without checking types.
    NoCheck,

    /// Allow unannotated values to default to `any`.
    #[default]
    NonStrict,

    /// Check uses against inferred types.
    Strict,
}
