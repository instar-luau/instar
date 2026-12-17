use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};

use instar_bridge::Progress as NativeProgress;
use serde_json::json;
use tokio::{runtime::Handle, sync::mpsc::Sender};

use tower_lsp_server::{
    gen_lsp_types::{ProgressParams, ProgressToken},
    jsonrpc::Result,
};

use crate::{connection::Operation, error::failure, transport::Frame};

pub(crate) type Registry = Mutex<HashMap<ProgressToken, Weak<Operation>>>;

pub(crate) struct Progress<'service> {
    output: &'service Sender<Frame>,
    token: Option<ProgressToken>,
    registry: &'service Registry,
    handle: Handle,
}

impl<'service> Progress<'service> {
    pub(crate) async fn begin(
        output: &'service Sender<Frame>,
        token: ProgressToken,
        operation: &Arc<Operation>,
        registry: &'service Registry,
    ) -> Result<Self> {
        let permit = output.reserve().await.map_err(failure)?;

        let frame = Frame::progress(ProgressParams {
            token: token.clone(),
            value: json!({"kind":"begin","title":"Instar","cancellable":true}),
        })?;

        registry
            .lock()
            .expect("Internal error: progress registry mutex is poisoned.")
            .insert(token.clone(), Arc::downgrade(operation));

        let progress = Self {
            output,
            token: Some(token),
            registry,
            handle: Handle::current(),
        };

        frame.begin(permit).await?;

        Ok(progress)
    }

    pub(crate) async fn finish(mut self) -> Result<()> {
        let permit = self.output.reserve().await.map_err(failure)?;

        if let Some(frame) = self.end() {
            permit.send(frame?);
        }

        Ok(())
    }

    fn end(&mut self) -> Option<Result<Frame>> {
        let token = self.token.take()?;

        self.registry
            .lock()
            .expect("Internal error: progress registry mutex is poisoned.")
            .remove(&token);

        Some(Frame::progress(ProgressParams {
            token,
            value: json!({"kind":"end"}),
        }))
    }
}

impl Drop for Progress<'_> {
    fn drop(&mut self) {
        if let Some(Ok(frame)) = self.end() {
            let output = self.output.clone();

            drop(self.handle.spawn(async move {
                drop(output.send(frame).await);
            }));
        }
    }
}

pub(crate) fn report(
    output: &Sender<Frame>,
    token: &ProgressToken,
    stage: NativeProgress<'_>,
) -> bool {
    let message = match stage {
        NativeProgress::Started(module) | NativeProgress::Finished(module) => module.to_owned(),

        NativeProgress::Advanced { completed, total } => {
            let unit = if total == 1 { "module" } else { "modules" };

            format!("{completed} of {total} {unit}")
        }
    };

    Frame::progress(ProgressParams {
        token: token.clone(),
        value: json!({"kind":"report","cancellable":true,"message":message}),
    })
    .is_ok_and(|frame| output.blocking_send(frame).is_ok())
}
