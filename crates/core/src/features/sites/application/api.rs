use crate::{
    Error, Result,
    contracts::sites::*,
    features::sites::domain::{inputs::*, views::*},
    message::Reply,
};
use std::path::PathBuf;
use tokio::sync::{mpsc, oneshot, watch};

pub(super) enum Request {
    Inspect(PathBuf, Reply<SiteInspection>),
    Create(CreateSite, Reply<SiteChange>),
    Update(SiteId, SitePatch, Reply<SiteChange>),
    Redeploy(SiteId, PathBuf, Reply<SiteChange>),
    Cancel(OperationId, Reply<()>),
    Start(SiteId, Reply<SiteRun>),
    Stop(RunId, Reply<()>),
    Delete(SiteId, Reply<SiteChange>),
    Export(SiteId, PathBuf, Reply<()>),
    Retry(Reply<()>),
}

#[derive(Clone)]
pub struct SitesWorkspace {
    pub(super) inbox: Option<mpsc::Sender<Request>>,
    pub(super) views: watch::Receiver<SitesWorkspaceSnapshot>,
}

impl SitesWorkspace {
    pub fn snapshot(&self) -> SitesWorkspaceSnapshot {
        self.views.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<SitesWorkspaceSnapshot> {
        self.views.clone()
    }

    async fn call<T>(&self, command: impl FnOnce(Reply<T>) -> Request) -> Result<T> {
        let inbox = self.inbox.as_ref().ok_or(Error::SitesUnavailable)?;
        let (reply, response) = oneshot::channel();
        inbox
            .send(command(reply))
            .await
            .map_err(|_| Error::Stopped)?;
        response.await.map_err(|_| Error::Stopped)?
    }

    pub async fn inspect(&self, source: impl Into<PathBuf>) -> Result<SiteInspection> {
        self.call(|reply| Request::Inspect(source.into(), reply))
            .await
    }
    pub async fn create_site(&self, input: CreateSite) -> Result<SiteChange> {
        self.call(|reply| Request::Create(input, reply)).await
    }
    pub async fn update_site(&self, site: SiteId, patch: SitePatch) -> Result<SiteChange> {
        self.call(|reply| Request::Update(site, patch, reply)).await
    }
    pub async fn redeploy(&self, site: SiteId, source: impl Into<PathBuf>) -> Result<SiteChange> {
        self.call(|reply| Request::Redeploy(site, source.into(), reply))
            .await
    }
    pub async fn cancel_deployment(&self, id: OperationId) -> Result<()> {
        self.call(|reply| Request::Cancel(id, reply)).await
    }
    pub async fn start_site(&self, site: SiteId) -> Result<SiteRun> {
        self.call(|reply| Request::Start(site, reply)).await
    }
    pub async fn stop_site(&self, run: RunId) -> Result<()> {
        self.call(|reply| Request::Stop(run, reply)).await
    }
    pub async fn delete_site(&self, site: SiteId) -> Result<SiteChange> {
        self.call(|reply| Request::Delete(site, reply)).await
    }
    pub async fn export_site(&self, site: SiteId, target: impl Into<PathBuf>) -> Result<()> {
        self.call(|reply| Request::Export(site, target.into(), reply))
            .await
    }
    pub async fn retry_pending(&self) -> Result<()> {
        self.call(Request::Retry).await
    }
}
