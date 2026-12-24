use std::process::ExitCode;

#[cfg(target_os = "linux")]
use super::allocator;

use super::{
    arguments::{Arguments, Command},
    assets, files,
    finding::Finding,
    interrupt,
    output::{self, Terminal},
    settings,
};

pub(crate) fn main() -> ExitCode {
    let arguments = Arguments::parse();
    let terminal = Terminal::new(&arguments);
    output::log(&terminal);

    #[cfg(target_os = "linux")]
    allocator::avoid_huge_pages();

    let notify = {
        let terminal = terminal.clone();
        let message = arguments.command.interrupted();

        move || terminal.interrupted(message)
    };

    let status = if arguments.command.is_watching() {
        0
    } else {
        130
    };

    let result = interrupt::listen(status, notify).and_then(|()| match &arguments.command {
        Command::Files(operation) => files::run(operation, &terminal),
        Command::Settings(options) => settings::run(options, &terminal),
        Command::Assets(options) => assets::run(options, &terminal).map(|()| 0),
        Command::Server => Ok(instar_server::run().map(|()| 0)?),
    });

    let status = result.unwrap_or_else(|error| {
        output::failure(&terminal, &Finding::failure(error.as_ref()));

        2
    });

    ExitCode::from(status)
}
