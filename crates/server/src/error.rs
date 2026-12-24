use std::{collections::BTreeSet, error, path::PathBuf};

use instar_project::causes;
use lsp_server::{ErrorCode, ResponseError};

pub(crate) type Result<Value> = std::result::Result<Value, Error>;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("{0}")]
    Invalid(String),

    #[error("{0}")]
    Refused(String),

    #[error("Could not check the types of these files.")]
    Unchecked(BTreeSet<PathBuf>),

    #[error("{0}")]
    Flags(String),

    #[error("The request was cancelled.")]
    Cancelled,

    #[error("{0}")]
    Failed(String),
}

impl Error {
    pub(crate) fn failed(error: &(dyn error::Error + 'static)) -> Self {
        Self::Failed(causes(error))
    }

    pub(crate) fn response(&self) -> ResponseError {
        let code = match self {
            Self::Invalid(_) => ErrorCode::InvalidParams,
            Self::Refused(_) | Self::Unchecked(_) => ErrorCode::RequestFailed,
            Self::Cancelled => ErrorCode::RequestCanceled,
            Self::Flags(_) | Self::Failed(_) => ErrorCode::InternalError,
        };

        ResponseError {
            code: code as i32,
            message: self.to_string(),
            data: None,
        }
    }
}

impl From<instar_project::Error> for Error {
    fn from(error: instar_project::Error) -> Self {
        Self::failed(&error)
    }
}

impl From<instar_assets::Error> for Error {
    fn from(error: instar_assets::Error) -> Self {
        Self::failed(&error)
    }
}

impl From<instar_types::Error> for Error {
    fn from(error: instar_types::Error) -> Self {
        if matches!(error, instar_types::Error::Flags) {
            return Self::Flags(error.to_string());
        }

        Self::failed(&error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Invalid(error.to_string())
    }
}
