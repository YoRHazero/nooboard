use std::{io, sync::Arc};
use thiserror::Error;

pub type Result<T> = std::result::Result<T, SitesError>;

#[derive(Clone, Debug, Error)]
pub enum SitesError {
    #[error("deployment ID is already in use")]
    DeploymentConflict,
    #[error("invalid service options")]
    InvalidOptions,
    #[error("site must contain a regular index.html file at the root")]
    MissingEntry,
    #[error("invalid path, symbolic link or unsupported file type")]
    InvalidPath,
    #[error("the input or output directory overlaps the managed repository")]
    Overlap,
    #[error("source files changed while copying")]
    SourceChanged,
    #[error("repository is already in use")]
    Locked,
    #[error("deployment does not belong to this site")]
    WrongSite,
    #[error("unknown deployment, operation or run")]
    NotFound,
    #[error("resource is in use or stopping")]
    Busy,
    #[error("port {0} is in use")]
    PortInUse(u16),
    #[error("operation cancelled")]
    Cancelled,
    #[error("service is closing or stopped")]
    Closed,
    #[error("timed out waiting for shutdown")]
    ShutdownTimeout,
    #[error("background task failed")]
    WorkerFailed,
    #[error("file or socket error: {0}")]
    Io(#[source] Arc<io::Error>),
}
impl From<io::Error> for SitesError {
    fn from(error: io::Error) -> Self {
        Self::Io(Arc::new(error))
    }
}
