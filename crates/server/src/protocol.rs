use std::sync::Arc;

use instar_assets::Library;
use lsp_server::Connection;

use super::{Client, capabilities, server::Server};

/// The editor disappeared, or does not speak the protocol.
#[derive(Debug, thiserror::Error)]
#[error("Lost the connection to the editor. {0}")]
pub struct Failure(String);

/// Serves the editor at the other end of stdin and stdout until it is done.
///
/// # Errors
/// The editor disappears before it says so.
///
/// # Panics
/// Panics if the operating system refuses to start threads.
pub fn run() -> Result<(), Failure> {
    let (connection, _threads) = Connection::stdio();

    serve(&connection, Library::default())
}

/// Serves the editor at the other end of a connection until it is done.
///
/// # Errors
/// The editor disappears before it says so.
///
/// # Panics
/// Panics if the operating system refuses to start threads.
pub fn serve(connection: &Connection, library: Library) -> Result<(), Failure> {
    let (id, parameters) = connection
        .initialize_start()
        .map_err(|error| Failure(error.to_string()))?;

    let client = Arc::new(Client::new(
        connection.sender.clone(),
        parameters["capabilities"].clone(),
    ));

    connection
        .initialize_finish(id, capabilities::capabilities(&client))
        .map_err(|error| Failure(error.to_string()))?;

    if Server::new(client, library, &parameters).run(&connection.receiver) {
        Ok(())
    } else {
        Err(Failure("It ended without a goodbye.".to_owned()))
    }
}
