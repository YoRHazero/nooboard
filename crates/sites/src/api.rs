pub use crate::{
    model::*,
    options::SitesOptions,
    subscription::{DeploymentTask, SitesEvent, SitesSnapshot, SitesSubscription},
};

use crate::{
    runtime::{Command, Manager, Reply},
    subscription::{Observer, Publisher},
};
use std::{path::PathBuf, time::Duration};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

/// Owns the service. Dropping the owner requests shutdown; use shutdown to await cleanup.
pub struct SitesService {
    handle: Sites,
    stop: CancellationToken,
    task: Option<JoinHandle<Result<()>>>,
    timeout: Duration,
}

/// Cloneable handle. No file or network resources are owned by callers.
#[derive(Clone)]
pub struct Sites {
    inbox: mpsc::Sender<Command>,
    views: Observer,
}

impl SitesService {
    /// Acquire the exclusive repository lock and index completed copies.
    /// No listeners are started until explicitly requested.
    pub async fn start(options: SitesOptions) -> Result<Self> {
        options.validate()?;
        let timeout = options.shutdown_timeout;
        let (inbox, commands) = mpsc::channel(options.queue_capacity);
        let views = Publisher::new(options.event_capacity);
        let stop = CancellationToken::new();
        let handle = Sites {
            inbox,
            views: views.observer(),
        };
        let manager = Manager::open(options, views, stop.clone()).await?;
        Ok(Self {
            handle,
            stop,
            task: Some(tokio::spawn(manager.run(commands))),
            timeout,
        })
    }
    pub fn handle(&self) -> Sites {
        self.handle.clone()
    }

    /// A timeout preserves the owner and the task. The caller can retry waiting.
    pub async fn shutdown(&mut self) -> Result<()> {
        self.stop.cancel();
        let Some(task) = self.task.as_mut() else {
            return Ok(());
        };
        let result = tokio::time::timeout(self.timeout, task)
            .await
            .map_err(|_| SitesError::ShutdownTimeout)?;
        self.task = None;
        result.map_err(|_| SitesError::WorkerFailed)?
    }
}
impl Drop for SitesService {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl Sites {
    async fn call<T>(&self, command: impl FnOnce(Reply<T>) -> Command) -> Result<T> {
        let (reply, receiver) = oneshot::channel();
        self.inbox
            .send(command(reply))
            .await
            .map_err(|_| SitesError::Closed)?;
        receiver.await.map_err(|_| SitesError::Closed)?
    }
    pub fn snapshot(&self) -> SitesSnapshot {
        self.views.snapshot()
    }
    pub fn subscribe(&self) -> SitesSubscription {
        self.views.subscribe()
    }

    pub async fn inspect(&self, source: impl Into<PathBuf>) -> Result<SiteInspection> {
        self.call(|reply| Command::Inspect(source.into(), reply))
            .await
    }
    /// Start a cancellable import. Completing it does not change a running site.
    pub async fn prepare_deployment(
        &self,
        site: SiteId,
        source: impl Into<PathBuf>,
    ) -> Result<DeploymentTask> {
        self.prepare_deployment_with_id(site, DeploymentId::new(), source)
            .await
    }
    /// Reserve this ID for a new copy. An existing copy is never replaced.
    pub async fn prepare_deployment_with_id(
        &self,
        site: SiteId,
        id: DeploymentId,
        source: impl Into<PathBuf>,
    ) -> Result<DeploymentTask> {
        self.call(|reply| Command::Prepare(site, id, source.into(), reply))
            .await
    }
    /// Requests cancellation. The task reply determines whether it beat the commit.
    pub async fn cancel_deployment(&self, id: OperationId) -> Result<()> {
        self.call(|reply| Command::Cancel(id, reply)).await
    }
    /// Check operation state and physical ownership before recovery or cleanup.
    pub async fn deployment_status(&self, id: DeploymentId) -> Result<DeploymentStatus> {
        self.call(|reply| Command::Status(id, reply)).await
    }
    /// Includes damaged copies and copies whose removal has not completed.
    pub async fn list_deployments(&self) -> Result<Vec<DeploymentId>> {
        self.call(Command::List).await
    }
    /// Returns Busy during removal and NotFound after successful removal.
    pub async fn deployment_info(&self, id: DeploymentId) -> Result<DeploymentInfo> {
        self.call(|reply| Command::Info(id, reply)).await
    }
    /// Copy just the public tree to a new directory. Existing destinations are never merged.
    /// Errors and cancellation leave any partial output in the caller's directory.
    pub async fn export_deployment(
        &self,
        id: DeploymentId,
        destination: impl Into<PathBuf>,
    ) -> Result<()> {
        self.call(|reply| Command::Export(id, destination.into(), reply))
            .await
    }
    /// Call only after releasing persisted references. Rejects active deployments,
    /// then waits for any remaining exports and response bodies before removal.
    /// Duplicate requests return Busy until completion. Failed removals can be retried.
    pub async fn remove_deployment(&self, id: DeploymentId) -> Result<()> {
        self.call(|reply| Command::Remove(id, reply)).await
    }
    pub async fn start_site(&self, request: StartSite) -> Result<SiteRun> {
        self.call(|reply| Command::Start(request, reply)).await
    }
    /// Atomically switch future requests on an existing listener.
    pub async fn activate_deployment(
        &self,
        run: RunId,
        deployment: DeploymentId,
    ) -> Result<SiteRun> {
        self.call(|reply| Command::Activate(run, deployment, reply))
            .await
    }
    pub async fn stop_site(&self, run: RunId) -> Result<()> {
        self.call(|reply| Command::Stop(run, reply)).await
    }
}
