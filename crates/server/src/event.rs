use std::path::PathBuf;

use gen_lsp_types::WorkspaceEdit;
use instar_types::View;
use instar_watcher::Change;
use lsp_server::{RequestId, Response};

use super::{folder::Waiting, publisher::Report};

pub(crate) enum Event {
    Changed {
        root: PathBuf,
        change: Change,
    },

    Checked {
        root: PathBuf,
        revision: u64,
        view: Option<View>,
    },

    Reported {
        root: PathBuf,
        report: Report,
    },

    Outdated {
        root: PathBuf,
    },

    Answered(Response),

    Edited {
        id: RequestId,
        edit: WorkspaceEdit,
    },

    Postponed {
        root: PathBuf,
        waiting: Waiting,
        revision: u64,
    },
}
