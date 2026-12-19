use crate::DeploymentInfo;
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Arc, RwLock},
};
use tokio_util::task::{TaskTracker, task_tracker::TaskTrackerToken};

/// The index contains only the immutable, validated public tree. HTTP lookups
/// never address staging, metadata or a different deployment.
pub(crate) struct Content {
    pub info: DeploymentInfo,
    pub root: PathBuf,
    pub files: BTreeSet<String>,
}
pub(crate) struct Deployment {
    content: Arc<Content>,
    readers: TaskTracker,
}

impl Deployment {
    pub fn new(info: DeploymentInfo, root: PathBuf, files: BTreeSet<String>) -> Self {
        Self {
            content: Arc::new(Content { info, root, files }),
            readers: TaskTracker::new(),
        }
    }
    pub fn info(&self) -> &DeploymentInfo {
        &self.content.info
    }
    pub fn lease(&self) -> Arc<Lease> {
        Arc::new(Lease {
            data: self.content.clone(),
            _reader: self.readers.token(),
        })
    }
    /// The catalog rejects new leases while this deployment is being removed.
    pub async fn drain(&self) {
        self.readers.close();
        self.readers.wait().await;
    }
}

pub(crate) struct Lease {
    data: Arc<Content>,
    _reader: TaskTrackerToken,
}

impl Lease {
    pub fn content(&self) -> &Content {
        &self.data
    }
}

/// One per listener. Only the short reference swap and clone take the lock.
#[derive(Clone)]
pub(crate) struct Current(Arc<RwLock<Arc<Lease>>>);

impl Current {
    pub fn new(deployment: &Deployment) -> Self {
        Self(Arc::new(RwLock::new(deployment.lease())))
    }
    pub fn load(&self) -> Arc<Lease> {
        self.0.read().unwrap().clone()
    }
    pub fn replace(&self, deployment: &Deployment) {
        *self.0.write().unwrap() = deployment.lease();
    }
}
