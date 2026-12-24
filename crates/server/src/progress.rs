use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gen_lsp_types::{ProgressNotification, ProgressParams, ProgressToken};
use instar_types::Monitor;
use serde_json::{Value, json};

use super::Client;

const DELAY: Duration = Duration::from_millis(500);

pub(crate) struct Progress {
    client: Arc<Client>,
    state: State,
}

enum State {
    Idle,
    Hidden(Instant),
    Requested,

    Shown {
        token: ProgressToken,
        counts: (usize, usize),
    },
}

impl Progress {
    pub(crate) fn new(client: Arc<Client>) -> Self {
        Self {
            client,
            state: State::Idle,
        }
    }

    pub(crate) fn start(&mut self) {
        if matches!(self.state, State::Idle | State::Hidden(_)) {
            self.state = State::Hidden(Instant::now());
        }
    }

    pub(crate) fn request(&mut self) -> bool {
        let is_due = matches!(self.state, State::Hidden(started) if started.elapsed() >= DELAY);

        if is_due {
            self.state = State::Requested;
        }

        is_due
    }

    pub(crate) fn show(&mut self, token: ProgressToken, name: &str) {
        if !matches!(self.state, State::Requested) {
            return;
        }

        self.send(
            &token,
            json!({
                "kind": "begin",
                "title": format!("Checking {name}"),
                "cancellable": true,
            }),
        );

        self.state = State::Shown {
            token,
            counts: (0, 0),
        };
    }

    pub(crate) fn update(&mut self, monitor: &Monitor) {
        let State::Shown { token, counts } = &mut self.state else {
            return;
        };

        let current = monitor.progress();

        if current == *counts || current.1 == 0 {
            return;
        }

        *counts = current;

        let token = token.clone();
        let (completed, total) = current;

        self.send(
            &token,
            json!({
                "kind": "report",
                "message": format!("{completed} of {total} modules"),
            }),
        );
    }

    pub(crate) fn has(&self, token: &ProgressToken) -> bool {
        matches!(&self.state, State::Shown { token: shown, .. } if shown == token)
    }

    pub(crate) fn stop(&mut self) {
        if let State::Shown { token, .. } = &self.state {
            self.send(token, json!({ "kind": "end" }));
        }

        self.state = State::Idle;
    }

    fn send(&self, token: &ProgressToken, value: Value) {
        self.client.notify::<ProgressNotification>(ProgressParams {
            token: token.clone(),
            value,
        });
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        self.stop();
    }
}
