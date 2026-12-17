use std::{
    fs::File,
    io::{self, Write as _},
    pin::Pin,
    task::{Context, Poll, ready},
};

use serde::Serialize;

use tokio::{
    io::AsyncWrite,
    sync::{
        mpsc::{self, OwnedPermit, Permit, Sender},
        oneshot,
    },
    task,
};

use tokio_util::sync::PollSender;

use tower_lsp_server::{
    gen_lsp_types::{ProgressParams, PublishDiagnosticsParams},
    jsonrpc::{Error, Id, IntoResponse, Response, Result},
};

use crate::error::failure;

const HEADER: usize = 40;

pub(super) struct Frame {
    bytes: Vec<u8>,
    start: usize,
    receipt: Receipt,
}

enum Receipt {
    None,
    Flush(oneshot::Sender<()>),
    Progress(oneshot::Sender<()>),
}

#[derive(Serialize)]
struct Success<'request, Output> {
    jsonrpc: &'static str,
    id: &'request Id,
    result: Output,
}

#[derive(Serialize)]
struct Notification<Parameters> {
    jsonrpc: &'static str,
    method: &'static str,
    params: Parameters,
}

impl Frame {
    fn encode(message: impl Serialize) -> Result<Self> {
        let mut bytes = Vec::with_capacity(512);
        bytes.resize(HEADER, 0);
        serde_json::to_writer(&mut bytes, &message).map_err(failure)?;

        let header = format!("Content-Length: {}\r\n\r\n", bytes.len() - HEADER);
        let start = HEADER - header.len();
        bytes[start..HEADER].copy_from_slice(header.as_bytes());

        Ok(Self {
            bytes,
            start,
            receipt: Receipt::None,
        })
    }

    pub(super) fn progress(params: ProgressParams) -> Result<Self> {
        Self::encode(Notification {
            jsonrpc: "2.0",
            method: "$/progress",
            params,
        })
    }

    pub(super) async fn begin(mut self, permit: Permit<'_, Self>) -> Result<()> {
        let (written, pending) = oneshot::channel();
        self.receipt = Receipt::Progress(written);
        permit.send(self);

        pending.await.map_err(failure)
    }

    pub(super) async fn publish(
        sender: &Sender<Self>,
        params: PublishDiagnosticsParams,
    ) -> Result<()> {
        let permit = sender.reserve().await.map_err(failure)?;

        permit.send(Self::encode(Notification {
            jsonrpc: "2.0",
            method: "textDocument/publishDiagnostics",
            params,
        })?);

        Ok(())
    }
}

struct Reply<Output>(Result<(OwnedPermit<Frame>, Output)>);

pub(super) async fn reply<Output: Serialize + Send + 'static>(
    sender: &Sender<Frame>,
    result: Result<Output>,
) -> impl IntoResponse + use<Output> {
    Reply(match result {
        Ok(value) => sender
            .clone()
            .reserve_owned()
            .await
            .map(|permit| (permit, value))
            .map_err(failure),

        Err(error) => Err(error),
    })
}

impl<Output: Serialize + Send + 'static> IntoResponse for Reply<Output> {
    fn is_notification() -> bool {
        false
    }

    fn into_response(self, id: Option<Id>) -> Option<Response> {
        let id = id?;

        let (permit, result) = match self.0 {
            Ok(pair) => pair,
            Err(error) => return Some(Response::from_error(id, error)),
        };

        match Frame::encode(Success {
            jsonrpc: "2.0",
            id: &id,
            result,
        }) {
            Ok(frame) => {
                permit.send(frame);

                None
            }

            Err(error) => {
                tracing::error!(%error, "Could not serialize response.");

                Some(Response::from_error(id, Error::internal_error()))
            }
        }
    }
}

pub(super) struct Output {
    sender: PollSender<Frame>,
    pending: Option<oneshot::Receiver<()>>,
}

impl Output {
    pub(super) fn open(
        mut file: File,
    ) -> (Self, Sender<Frame>, impl Future<Output = io::Result<()>>) {
        let (sender, mut receiver) = mpsc::channel::<Frame>(1);

        let output = Self {
            sender: PollSender::new(sender.clone()),
            pending: None,
        };

        let writer = task::spawn_blocking(move || {
            while let Some(frame) = receiver.blocking_recv() {
                file.write_all(&frame.bytes[frame.start..])?;

                match frame.receipt {
                    Receipt::None => {}

                    Receipt::Flush(flushed) => {
                        flushed.send(()).map_err(|()| io::ErrorKind::BrokenPipe)?;
                    }

                    Receipt::Progress(written) => written.send(()).unwrap_or_default(),
                }
            }

            Ok(())
        });

        (output, sender, async move {
            writer.await.map_err(io::Error::other)?
        })
    }
}

impl AsyncWrite for Output {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        ready!(self.as_mut().poll_flush(context))?;
        ready!(self.sender.poll_reserve(context)).map_err(|_| io::ErrorKind::BrokenPipe)?;
        let (flushed, pending) = oneshot::channel();

        self.sender
            .send_item(Frame {
                bytes: bytes.to_vec(),
                start: 0,
                receipt: Receipt::Flush(flushed),
            })
            .map_err(|error| io::Error::new(io::ErrorKind::BrokenPipe, error.to_string()))?;

        self.pending = Some(pending);

        Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        if let Some(pending) = &mut self.pending {
            ready!(Pin::new(pending).poll(context)).map_err(|_| io::ErrorKind::BrokenPipe)?;
            self.pending = None;
        }

        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.poll_flush(context)
    }
}
