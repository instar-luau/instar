use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
};

use tower_lsp_server::{
    gen_lsp_types::{ProgressToken, PublishDiagnosticsParams, Uri},
    jsonrpc::Result,
};

use super::protocol::Service;

use crate::{
    analysis,
    connection::{Consistency, Priority, Target},
    discovery, files,
    output::messages,
    transport::Frame,
};

impl Service {
    pub(super) async fn publish(&self, uri: Uri, should_report_progress: bool) -> Result<()> {
        let token = if should_report_progress && self.has_capability("/window/workDoneProgress") {
            let token = ProgressToken::String(format!(
                "instar/{}",
                self.sequence.fetch_add(1, Ordering::Relaxed)
            ));

            self.client.create_work_done_progress(token.clone()).await?;

            Some(token)
        } else {
            None
        };

        self.perform(
            Consistency::Current,
            Priority::Background,
            token,
            |operation| async move {
                let mut target = Target::Uri(uri);
                let mut pending = None;

                let discovery = loop {
                    let is_ready = self.is_configuration_ready();

                    let (publications, continuation, discovery) = self
                        .connection
                        .query(target, Arc::clone(&operation), move |project, frontend| {
                            let batch = if let Some(batch) = pending {
                                batch
                            } else {
                                let (batch, preview) = analysis::prepare(project)?;

                                if !preview.is_empty() {
                                    return Ok((
                                        preview,
                                        Some((batch, Box::new(project.capture()))),
                                        None,
                                    ));
                                }

                                batch
                            };

                            let publications = analysis::check(project, frontend, batch)?;

                            let discovery = if is_ready {
                                discovery::start(project)
                            } else {
                                None
                            };

                            Ok((publications, None, discovery))
                        })
                        .await?;

                    for publication in publications {
                        Frame::publish(&self.output, publication).await?;
                    }

                    let Some((batch, snapshot)) = continuation else {
                        break discovery;
                    };

                    pending = Some(batch);
                    target = Target::Snapshot(snapshot);
                };

                if let Some((snapshot, job)) = discovery {
                    let indexing = Arc::clone(&operation);

                    let errors = self
                        .connection
                        .query(
                            Target::Discovery(snapshot),
                            operation,
                            move |project, frontend| {
                                discovery::collect(project, frontend, &indexing, job)
                            },
                        )
                        .await?;

                    for error in errors {
                        messages::report(&self.client, error).await;
                    }
                }

                Ok(())
            },
        )
        .await
    }

    pub(super) async fn revalidate(&self, should_report_progress: bool) -> Result<()> {
        self.report_configurations().await?;
        let roots = self.connection.control(|state| state.roots()).await?;

        self.publish_roots(roots, should_report_progress).await
    }

    async fn publish_roots(&self, roots: Vec<Uri>, should_report_progress: bool) -> Result<()> {
        for root in roots {
            if let Err(error) = self.publish(root, should_report_progress).await {
                messages::report(&self.client, error).await;
            }
        }

        self.report_configurations().await
    }

    pub(super) async fn clear(&self, uri: Uri) -> Result<()> {
        Frame::publish(
            &self.output,
            PublishDiagnosticsParams::new(uri, None, Vec::new()),
        )
        .await
    }

    pub(super) async fn refresh_hints(&self) {
        if self.has_capability("/workspace/inlayHint/refreshSupport")
            && let Err(error) = self.client.inlay_hint_refresh().await
        {
            messages::warning(&self.client, &error).await;
        }
    }

    async fn refresh(&self, is_structural: bool) {
        if self.has_capability("/workspace/semanticTokens/refreshSupport")
            && let Err(error) = self.client.semantic_tokens_refresh().await
        {
            messages::warning(&self.client, &error).await;
        }

        self.refresh_hints().await;

        if is_structural
            && self.has_capability("/workspace/foldingRange/refreshSupport")
            && let Err(error) = self.client.folding_range_refresh().await
        {
            messages::warning(&self.client, &error).await;
        }
    }

    pub(super) async fn maintain(&self, should_report_progress: bool) -> Result<()> {
        self.register(true).await?;
        self.refresh(true).await;
        self.revalidate(should_report_progress).await?;

        Ok(())
    }

    pub(super) async fn changed(&self, paths: Vec<PathBuf>, is_modification: bool) -> Result<()> {
        let changes = self
            .connection
            .control(move |state| files::changed(state, &paths, is_modification))
            .await?;

        self.maintain_changes(changes).await
    }

    pub(super) async fn maintain_changes(&self, changes: files::Changes) -> Result<()> {
        if changes.roots.is_empty() {
            return Ok(());
        }

        if changes.is_structural {
            self.register(true).await?;
            self.report_configurations().await?;
        }

        self.refresh(changes.is_structural).await;

        self.publish_roots(changes.roots, false).await
    }
}
