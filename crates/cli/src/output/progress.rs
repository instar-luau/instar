use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use eyre::{Result, WrapErr as _};
use indicatif::{ProgressBar, ProgressStyle};

use super::delivery;
use crate::{arguments::Operation, paths::relative};

#[derive(Clone)]
pub(crate) struct Progress {
    bar: ProgressBar,
    state: Arc<Mutex<State>>,
    root: PathBuf,
    action: &'static str,
    operation: &'static str,
    is_concurrent: bool,
    width: usize,
    terminal: console::Term,
}

#[derive(Default)]
struct State {
    active: BTreeSet<String>,
    completed: BTreeSet<String>,
    total: Option<usize>,
    position: usize,
    has_begun: bool,
}

impl Progress {
    pub(crate) fn new(operation: &Operation, root: &Path) -> Result<Self> {
        let (action, operation_name) = match operation {
            Operation::Check(_) => ("Checking", "check"),
            Operation::Format(_) => ("Formatting", "formatting"),
            Operation::Lint(_) => ("Linting", "linting"),
        };

        let is_concurrent = !matches!(operation, Operation::Check(_));
        let bar = delivery::progress();

        bar.set_style(
            ProgressStyle::with_template("{msg}")
                .wrap_err("Could not configure the progress display.")?,
        );

        delivery::root(root);

        let progress = Self {
            bar,
            state: Arc::default(),
            root: root.to_owned(),
            action,
            operation: operation_name,
            is_concurrent,
            width: action.len().max("Writing".len()) + 2,
            terminal: console::Term::stderr(),
        };

        progress.update(&State::default());

        Ok(progress)
    }

    pub(crate) fn reset(&self, files: usize) {
        let state = State {
            total: self.is_concurrent.then_some(files),
            has_begun: self.action == "Writing",
            ..State::default()
        };

        self.bar.reset();
        self.update(&state);

        *self
            .state
            .lock()
            .expect("Internal error: the progress-state lock is poisoned.") = state;

        if !self.bar.is_hidden() {
            self.bar.enable_steady_tick(Duration::from_millis(100));
        }
    }

    pub(crate) fn writing(&self, files: usize) -> Self {
        let progress = Self {
            state: Arc::default(),
            action: "Writing",
            operation: "writes",
            is_concurrent: true,
            ..self.clone()
        };

        progress.reset(files);
        progress.bar.force_draw();

        progress
    }

    pub(crate) fn start(&self, module: &str) {
        let mut state = self
            .state
            .lock()
            .expect("Internal error: the progress-state lock is poisoned.");

        state.has_begun = true;

        if !self.is_concurrent {
            state.active.clear();
        }

        if state.active.insert(module.to_owned()) {
            delivery::file(
                self.action,
                &relative(Path::new(module), &self.root),
                self.width,
            );
        }

        self.update(&state);
    }

    pub(crate) fn finish(&self, module: &str) {
        let mut state = self
            .state
            .lock()
            .expect("Internal error: the progress-state lock is poisoned.");

        state.active.remove(module);
        state.completed.insert(module.to_owned());

        if self.is_concurrent {
            state.position = state.completed.len();
        }

        self.update(&state);
    }

    pub(crate) fn process<Value>(&self, module: &str, execute: impl FnOnce() -> Value) -> Value {
        self.start(module);
        let result = execute();
        self.finish(module);

        result
    }

    pub(crate) fn advance(&self, completed: usize, total: usize) {
        let mut state = self
            .state
            .lock()
            .expect("Internal error: the progress-state lock is poisoned.");

        state.active.clear();
        state.has_begun = true;
        state.total = Some(total);
        state.position = completed;
        self.update(&state);
    }

    pub(crate) fn files(&self) -> usize {
        self.state
            .lock()
            .expect("Internal error: the progress-state lock is poisoned.")
            .completed
            .len()
    }

    pub(crate) fn clear(&self) {
        self.bar.finish_and_clear();
    }

    fn update(&self, state: &State) {
        if self.bar.is_hidden() {
            return;
        }

        let is_complete =
            state.active.is_empty() && state.total.is_some_and(|total| state.position == total);

        let mut message = if !state.has_begun {
            console::style(format!(
                "Preparing {}{}",
                self.operation,
                delivery::ellipsis()
            ))
            .for_stderr()
            .cyan()
            .bold()
            .to_string()
        } else if is_complete {
            console::style(format!(
                "Finalizing {}{}",
                self.operation,
                delivery::ellipsis()
            ))
            .for_stderr()
            .cyan()
            .bold()
            .to_string()
        } else {
            let counts = state.total.map_or_else(String::new, |total| {
                let unit = if self.is_concurrent { "file" } else { "module" };

                let plural = if self.is_concurrent {
                    "files"
                } else {
                    "modules"
                };

                format!(
                    "{}/{total} {}",
                    state.position,
                    delivery::plural(total, unit, plural),
                )
            });

            let action = console::style(self.action).for_stderr().cyan().bold();

            if counts.is_empty() {
                action.to_string()
            } else {
                format!("{action}  {counts}")
            }
        };

        let suffix = if state.active.len() > 1 {
            format!("{}{} active", delivery::separator(), state.active.len())
        } else {
            String::new()
        };

        if let Some(module) = state.active.first() {
            let path = relative(Path::new(module), &self.root)
                .display()
                .to_string();

            let width = usize::from(self.terminal.size().1);

            let available = width.saturating_sub(
                console::measure_text_width(&message) + console::measure_text_width(&suffix) + 2,
            );

            if available > console::measure_text_width(delivery::ellipsis()) {
                message.push_str("  ");

                message.push_str(&console::truncate_str(
                    &path,
                    available,
                    delivery::ellipsis(),
                ));
            }
        }

        message.push_str(&suffix);
        self.bar.set_message(message);
    }
}
