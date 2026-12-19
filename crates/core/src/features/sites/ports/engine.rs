use crate::contracts::{PortFuture, sites::*};
use std::path::PathBuf;
use tokio::sync::watch;

pub(crate) trait Engine: Send + Sync {
    fn subscribe(&self) -> watch::Receiver<SitesSnapshot>;
    fn inspect(&self, source: PathBuf) -> PortFuture<'_, SiteInspection>;
    fn prepare(
        &self,
        site: SiteId,
        id: DeploymentId,
        source: PathBuf,
    ) -> PortFuture<'_, DeploymentInfo>;
    fn cancel(&self, id: OperationId) -> PortFuture<'_, ()>;
    fn list(&self) -> PortFuture<'_, Vec<DeploymentId>>;
    fn status(&self, id: DeploymentId) -> PortFuture<'_, DeploymentStatus>;
    fn remove(&self, id: DeploymentId) -> PortFuture<'_, ()>;
    fn export(&self, id: DeploymentId, target: PathBuf) -> PortFuture<'_, ()>;
    fn start(&self, request: StartSite) -> PortFuture<'_, SiteRun>;
    fn activate(&self, run: RunId, id: DeploymentId) -> PortFuture<'_, SiteRun>;
    fn stop(&self, run: RunId) -> PortFuture<'_, ()>;
}

pub(crate) trait EngineOwner: Send {
    fn shutdown(&mut self) -> PortFuture<'_, ()>;
}
