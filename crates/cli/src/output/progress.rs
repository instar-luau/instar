use std::{fmt::Write, time::Duration};

use indicatif::{ProgressBar, ProgressState, ProgressStyle};

use super::Terminal;

pub(crate) struct Progress(ProgressBar);

impl Progress {
    pub(crate) fn new(
        terminal: &Terminal,
        action: &'static str,
        unit: &'static str,
        counts: impl Fn() -> (usize, usize) + Clone + Send + Sync + 'static,
    ) -> Self {
        let bar = terminal.bar.clone();

        if bar.is_hidden() {
            return Self(bar);
        }

        let ellipsis = terminal.ellipsis();

        let status = move |_: &ProgressState, output: &mut dyn Write| {
            let action = console::style(action).for_stderr().cyan().bold();

            let _result = match counts() {
                (_, 0) => write!(output, "{action}{ellipsis}"),
                (completed, total) => write!(output, "{action}  {completed}/{total} {unit}"),
            };
        };

        bar.reset();

        bar.set_style(
            ProgressStyle::with_template("{status}")
                .expect("valid template")
                .with_key("status", status),
        );

        bar.enable_steady_tick(Duration::from_millis(100));

        Self(bar)
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        if !self.0.is_hidden() {
            self.0.finish_and_clear();
        }
    }
}
