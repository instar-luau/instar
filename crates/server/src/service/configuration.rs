use std::{collections::BTreeMap, sync::atomic::Ordering};

use instar_core::workspace::Layers;
use serde_json::Value;

use tower_lsp_server::{
    gen_lsp_types::{ConfigurationItem, PublishDiagnosticsParams, Range, Uri},
    jsonrpc::{Error, Result},
};

use super::protocol::Service;

use crate::{
    configuration::Configuration,
    document,
    output::{diagnostics, messages},
    transport::Frame,
};

impl Service {
    pub(super) async fn report_configurations(&self) -> Result<()> {
        let changes = self
            .connection
            .control(|state| {
                let current: BTreeMap<_, _> = state
                    .projects
                    .values()
                    .filter_map(|project| project.workspace.layers())
                    .flat_map(Layers::errors)
                    .collect();

                let mut changes = Vec::new();

                for (path, error) in &current {
                    if state.configuration_errors.get(path) != Some(error) {
                        let diagnostic =
                            diagnostics::error(Range::default(), "configuration", error.clone());

                        changes.push((document::uri(path)?, vec![diagnostic]));
                    }
                }

                for path in state.configuration_errors.keys() {
                    if !current.contains_key(path) {
                        changes.push((document::uri(path)?, Vec::new()));
                    }
                }

                state.configuration_errors = current;

                Ok(changes)
            })
            .await?;

        for (uri, diagnostics) in changes {
            Frame::publish(
                &self.output,
                PublishDiagnosticsParams::new(uri, None, diagnostics),
            )
            .await?;
        }

        Ok(())
    }

    async fn settings(&self, value: Value, root: Option<&Uri>) -> Option<Configuration> {
        match Configuration::load(value) {
            Ok(configuration) => Some(configuration),

            Err(error) => {
                let error = match root {
                    Some(root) => Error::invalid_params(format!("{root}: {}", error.message)),
                    None => error,
                };

                messages::report(&self.client, error).await;

                None
            }
        }
    }

    pub(super) async fn configuration(&self, settings: Option<Value>) -> Result<Option<bool>> {
        let sequence = self
            .configuration_sequence
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |sequence| {
                sequence.checked_add(1)
            })
            .map_err(|_sequence| Error::internal_error())?;

        let result = async {
            let settings = match settings
                .map(|settings| settings.get("instar").cloned().unwrap_or(settings))
                .filter(|settings| !settings.is_null())
            {
                Some(value) => self.settings(value, None).await,
                None => None,
            };

            let roots = self
                .connection
                .control(move |state| {
                    state.configuration_revision = state.configuration_revision.max(sequence);

                    state.roots()
                })
                .await?;

            let configurations = if self.has_capability("/workspace/configuration") {
                let items = if roots.is_empty() {
                    vec![ConfigurationItem {
                        scope_uri: None,
                        section: Some("instar".to_owned()),
                    }]
                } else {
                    roots
                        .iter()
                        .map(|uri| ConfigurationItem {
                            scope_uri: Some(uri.clone()),
                            section: Some("instar".to_owned()),
                        })
                        .collect()
                };

                let expected = items.len();
                let values = self.client.configuration(items).await?;

                if values.len() != expected {
                    return Err(Error::invalid_params(
                        "Client returned an incorrect number of configurations.",
                    ));
                }

                let mut configurations = Vec::with_capacity(expected);

                for (index, value) in values.into_iter().enumerate() {
                    configurations.push(if value.is_null() {
                        settings.clone()
                    } else {
                        self.settings(value, roots.get(index)).await
                    });
                }

                configurations
            } else {
                vec![settings.clone(); roots.len().max(1)]
            };

            self.connection
                .control(move |state| {
                    if sequence < state.configuration_revision {
                        return Ok(None);
                    }

                    let paths = roots
                        .iter()
                        .map(document::path)
                        .collect::<Result<Vec<_>>>()?;

                    if paths.iter().any(|path| !state.projects.contains_key(path)) {
                        return Err(Error::content_modified());
                    }

                    let mut refresh_hints = None;

                    let fallback = if roots.is_empty() {
                        configurations.first().and_then(Option::as_ref)
                    } else {
                        settings.as_ref()
                    };

                    if let Some(configuration) = fallback
                        && &state.configuration != configuration
                    {
                        refresh_hints = Some(state.configuration.hints != configuration.hints);
                        state.configuration.clone_from(configuration);
                    }

                    for (path, configuration) in paths.into_iter().zip(configurations) {
                        let Some(configuration) = configuration else {
                            continue;
                        };

                        let project = state
                            .projects
                            .get_mut(&path)
                            .ok_or_else(Error::content_modified)?;

                        if project.configuration != configuration {
                            *refresh_hints.get_or_insert(false) |=
                                project.configuration.hints != configuration.hints;

                            project.edited()?;
                            project.configuration = configuration;
                        }
                    }

                    Ok(refresh_hints)
                })
                .await
        }
        .await;

        self.configuration_completed
            .fetch_max(sequence + 1, Ordering::Release);

        result
    }
}
