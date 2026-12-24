use std::{
    io::{self, Write},
    panic,
};

use tracing::level_filters::LevelFilter;

use super::{Terminal, diagnostics::failure};
use crate::finding::{Finding, Severity};

struct Writer(Terminal);

impl Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.bar.suspend(|| io::stderr().write(bytes))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) fn log(terminal: &Terminal) {
    let writer = terminal.clone();

    tracing_subscriber::fmt()
        .with_max_level(if terminal.is_debugging() {
            LevelFilter::DEBUG
        } else {
            LevelFilter::WARN
        })
        .with_ansi(console::colors_enabled_stderr())
        .with_target(false)
        .without_time()
        .with_writer(move || Writer(writer.clone()))
        .init();

    let terminal = terminal.clone();

    panic::set_hook(Box::new(move |information| {
        terminal.bar.finish_and_clear();

        failure(
            &terminal,
            &Finding {
                severity: Severity::Failure,
                code: None,
                message: format!("Internal error: {information}"),
                place: None,
            },
        );
    }));
}
