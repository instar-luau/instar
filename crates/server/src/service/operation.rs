use std::{
    future::Future,
    ops::ControlFlow,
    sync::{Arc, MutexGuard},
};

use instar_bridge::Frontend;

use tower_lsp_server::{
    gen_lsp_types::{ProgressToken, Range, TextEdit, Uri},
    jsonrpc::Result,
};

use super::protocol::{Queries, Query, Service};

use crate::{
    connection::{Consistency, Operation, Priority, Target},
    error::failure,
    output::{messages, progress::Progress},
    project::Project,
};

type Local<Input, Output> = fn(&mut Project, &Input) -> Result<ControlFlow<Output>>;
type Slot<Input, Output> = fn(&mut Queries) -> &mut Query<Input, Output>;

impl Service {
    pub(super) async fn perform<Output, Pending>(
        &self,
        consistency: Consistency,
        priority: Priority,
        token: Option<ProgressToken>,
        execute: impl FnOnce(Arc<Operation>) -> Pending + Send,
    ) -> Result<Output>
    where
        Output: Send,
        Pending: Future<Output = Result<Output>> + Send,
    {
        let operation = Arc::new(Operation::new(
            consistency,
            priority,
            token.clone().map(|token| (self.output.downgrade(), token)),
        ));

        let Some(token) = token else {
            return execute(operation).await;
        };

        let progress = Progress::begin(&self.output, token, &operation, &self.progress).await?;
        let result = execute(Arc::clone(&operation)).await;
        progress.finish().await?;

        operation.check().and(result)
    }

    fn queries(&self) -> MutexGuard<'_, Queries> {
        let mut queries = self
            .queries
            .lock()
            .expect("Internal error: query mutex is poisoned.");

        let revision = self.connection.revision();

        if queries.revision != revision {
            *queries = Queries {
                revision,
                ..Queries::default()
            };
        }

        queries
    }

    async fn cached<Input, Output, Pending>(
        &self,
        parameters: Input,
        slot: Slot<Input, Output>,
        has_progress: bool,
        execute: impl FnOnce(Input) -> Pending + Send,
    ) -> Result<Arc<Output>>
    where
        Input: Clone + PartialEq + Send,
        Output: Send + Sync,
        Pending: Future<Output = Result<(Output, bool)>> + Send,
    {
        if has_progress
            || !self
                .registrations
                .try_lock()
                .is_ok_and(|state| state.watches_files())
        {
            return execute(parameters).await.map(|(value, _)| Arc::new(value));
        }

        let revision = {
            let mut queries = self.queries();

            if let Some((input, output)) = slot(&mut queries)
                && *input == parameters
            {
                return Ok(Arc::clone(output));
            }

            queries.revision
        };

        let (output, is_reusable) = execute(parameters.clone()).await?;
        let output = Arc::new(output);

        if is_reusable {
            let mut queries = self.queries();

            if queries.revision == revision {
                *slot(&mut queries) = Some((parameters, Arc::clone(&output)));
            }
        }

        Ok(output)
    }

    pub(super) async fn syntax<Input, Output>(
        &self,
        uri: Uri,
        token: Option<ProgressToken>,
        parameters: Input,
        slot: Slot<Input, Output>,
        execute: fn(&mut Project, &Input) -> Result<Output>,
    ) -> Result<Arc<Output>>
    where
        Input: Clone + PartialEq + Send + 'static,
        Output: Send + Sync + 'static,
    {
        self.cached(parameters, slot, token.is_some(), |parameters| {
            self.source(
                Consistency::Snapshot,
                uri.clone(),
                token,
                parameters,
                move |project, parameters| {
                    let result = execute(project, &parameters)?;

                    Ok((result, project.can_reuse(&uri)))
                },
            )
        })
        .await
    }

    pub(super) async fn inspect<Input, Output>(
        &self,
        uri: Uri,
        token: Option<ProgressToken>,
        parameters: Input,
        slot: Slot<Input, Output>,
        execute: impl FnOnce(&mut Project, &mut Frontend<'_>, Input) -> Result<Output> + Send + 'static,
    ) -> Result<Arc<Output>>
    where
        Input: Clone + PartialEq + Send + 'static,
        Output: Send + Sync + 'static,
    {
        self.read(
            (Consistency::Snapshot, uri, token),
            parameters,
            slot,
            None,
            move |project, frontend, parameters| {
                execute(project, frontend, parameters).map(|value| (value, true))
            },
        )
        .await
    }

    pub(super) async fn read<Input, Output>(
        &self,
        (consistency, uri, token): (Consistency, Uri, Option<ProgressToken>),
        parameters: Input,
        slot: Slot<Input, Output>,
        local: Option<Local<Input, Output>>,
        execute: impl FnOnce(&mut Project, &mut Frontend<'_>, Input) -> Result<(Output, bool)>
        + Send
        + 'static,
    ) -> Result<Arc<Output>>
    where
        Input: Clone + PartialEq + Send + 'static,
        Output: Send + Sync + 'static,
    {
        self.cached(parameters, slot, token.is_some(), |parameters| async move {
            let query_uri = uri.clone();

            let query = move |project: &mut Project, frontend: &mut Frontend<'_>, parameters| {
                let (output, is_reusable) = execute(project, frontend, parameters)?;

                Ok((output, is_reusable && project.can_reuse(&query_uri)))
            };

            if let Some(local) = local {
                let source_uri = uri.clone();

                self.source_or_query(
                    consistency,
                    uri,
                    token,
                    parameters,
                    move |project, parameters| {
                        Ok(local(project, parameters)?
                            .map_break(|result| (result, project.can_reuse(&source_uri))))
                    },
                    query,
                )
                .await
            } else {
                self.query(consistency, uri, token, parameters, query).await
            }
        })
        .await
    }

    pub(super) async fn query<Parameters, Output>(
        &self,
        consistency: Consistency,
        uri: Uri,
        token: Option<ProgressToken>,
        parameters: Parameters,
        execute: impl FnOnce(&mut Project, &mut Frontend<'_>, Parameters) -> Result<Output>
        + Send
        + 'static,
    ) -> Result<Output>
    where
        Parameters: Send + 'static,
        Output: Send + 'static,
    {
        self.perform(consistency, Priority::Interactive, token, |operation| {
            self.connection
                .query(Target::Uri(uri), operation, move |project, frontend| {
                    execute(project, frontend, parameters)
                })
        })
        .await
    }

    pub(super) async fn source<Parameters, Output>(
        &self,
        consistency: Consistency,
        uri: Uri,
        token: Option<ProgressToken>,
        parameters: Parameters,
        execute: impl FnOnce(&mut Project, Parameters) -> Result<Output> + Send + 'static,
    ) -> Result<Output>
    where
        Parameters: Send + 'static,
        Output: Send + 'static,
    {
        self.perform(consistency, Priority::Interactive, token, |operation| {
            self.connection
                .source(uri, operation, move |project| execute(project, parameters))
        })
        .await
    }

    pub(super) async fn source_or_query<Parameters, Output>(
        &self,
        consistency: Consistency,
        uri: Uri,
        token: Option<ProgressToken>,
        parameters: Parameters,
        source: impl FnOnce(&mut Project, &Parameters) -> Result<ControlFlow<Output>> + Send + 'static,
        query: impl FnOnce(&mut Project, &mut Frontend<'_>, Parameters) -> Result<Output>
        + Send
        + 'static,
    ) -> Result<Output>
    where
        Parameters: Send + 'static,
        Output: Send + 'static,
    {
        self.perform(consistency, Priority::Interactive, token, |operation| {
            self.connection
                .dispatch(uri.clone(), operation, move |project| {
                    if let ControlFlow::Break(output) = source(project, &parameters)? {
                        return Ok(ControlFlow::Break(output));
                    }

                    let module = project.module(&uri)?;
                    let document = project.snapshot(&module)?;
                    let mut snapshot = project.capture();

                    if document.version.is_none() {
                        snapshot.borrowed.insert(module, document);
                    }

                    Ok(ControlFlow::Continue((
                        Box::new(snapshot),
                        Box::new(move |project, frontend| query(project, frontend, parameters)),
                    )))
                })
        })
        .await
    }

    pub(super) async fn format(
        &self,
        uri: Uri,
        token: Option<ProgressToken>,
        range: Option<Range>,
    ) -> Result<Option<Vec<TextEdit>>> {
        self.perform(
            Consistency::Current,
            Priority::Interactive,
            token,
            |operation| async move {
                let permit = Arc::clone(&self.formatting)
                    .acquire_owned()
                    .await
                    .map_err(failure)?;

                self.connection
                    .formatting(uri, operation, permit, range)
                    .await
            },
        )
        .await
    }

    pub(super) async fn notify<Parameters>(
        &self,
        uri: Uri,
        parameters: Parameters,
        execute: impl FnOnce(&mut Project, Parameters) -> Result<()> + Send + 'static,
    ) where
        Parameters: Send + 'static,
    {
        let result = async {
            self.connection
                .update(uri.clone(), move |project| execute(project, parameters))
                .await?;

            self.publish(uri, false).await
        }
        .await;

        if let Err(error) = result {
            messages::report(&self.client, error).await;
        }
    }
}
