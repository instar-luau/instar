#[cfg(unix)]
use std::os::unix::io::AsFd as _;

#[cfg(windows)]
use std::os::windows::io::AsHandle as _;

use std::{
    fs::File,
    future, io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
};

use eyre::{Result, WrapErr as _};
use tokio::{io::simplex, runtime::Builder, task};
use tokio_util::{io::SyncIoBridge, sync::CancellationToken};

use tower_lsp_server::{
    ExitedError, LspService, Server,
    jsonrpc::{FromParams as _, Request, Response},
};

use tower_service::Service as RequestService;

use super::{connection::Connection, service::Service, transport::Output};

const INPUT_CAPACITY: usize = 8192;

struct Transport(LspService<Service>);

impl RequestService<Request> for Transport {
    type Response = Option<Response>;
    type Error = ExitedError;
    type Future = <LspService<Service> as RequestService<Request>>::Future;

    fn poll_ready(&mut self, context: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.0.poll_ready(context)
    }

    fn call(&mut self, request: Request) -> Self::Future {
        if request.method() == "shutdown"
            && let Err(error) = <()>::from_params(request.params().cloned())
        {
            let response = request
                .id()
                .cloned()
                .map(|id| Response::from_error(id, error));

            return Box::pin(future::ready(Ok(response)));
        }

        self.0.call(request)
    }
}

/// Serve LSP over stdio. Exit `0` on shutdown or cancellation, `1` on unexpected disconnect.
///
/// # Errors
/// Runtime or worker startup failed, or the worker failed to stop.
pub fn run(cancellation: &CancellationToken) -> Result<u8> {
    let runtime = Builder::new_current_thread()
        .build()
        .wrap_err("Could not create the server runtime.")?;

    #[cfg(unix)]
    let output = io::stdout().as_fd().try_clone_to_owned();

    #[cfg(windows)]
    let output = io::stdout().as_handle().try_clone_to_owned();

    let output = File::from(output.wrap_err("Could not open server output.")?);
    let connection = Arc::new(Connection::new().wrap_err("Could not start the analysis worker.")?);
    let has_shutdown = Arc::new(AtomicBool::new(false));

    let served = runtime.block_on(async {
        let (output, sender, write) = Output::open(output);

        let (service, socket) =
            Service::build(Arc::clone(&connection), Arc::clone(&has_shutdown), sender);

        let (input, sender) = simplex(INPUT_CAPACITY);

        drop(task::spawn_blocking(move || {
            let mut writer = SyncIoBridge::new(sender);

            if let Err(error) = io::copy(&mut io::stdin().lock(), &mut writer)
                && error.kind() != io::ErrorKind::BrokenPipe
            {
                tracing::error!(%error, "Could not read server input.");
            }
        }));

        let serving = Server::new(input, output, socket)
            .concurrency_level(usize::MAX)
            .serve(Transport(service));

        tokio::select! {
            result = async { tokio::try_join!(async { serving.await; Ok(()) }, write) } => result,
            () = cancellation.cancelled() => Ok(((), ())),
        }
    });

    let stopped = connection.stop();
    runtime.shutdown_background();
    stopped.wrap_err("Could not stop the analysis worker.")?;
    served.wrap_err("Could not write server output.")?;

    Ok(u8::from(
        !has_shutdown.load(Ordering::Relaxed) && !cancellation.is_cancelled(),
    ))
}
