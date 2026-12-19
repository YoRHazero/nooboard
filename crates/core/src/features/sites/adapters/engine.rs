use crate::{
    contracts::{PortFuture, sites::*},
    features::sites::ports::engine::{Engine, EngineOwner},
};
use std::path::PathBuf;
use tokio::sync::watch;

impl EngineOwner for nooboard_sites::SitesService {
    fn shutdown(&mut self) -> PortFuture<'_, ()> {
        Box::pin(async move { Ok(self.shutdown().await?) })
    }
}

impl Engine for nooboard_sites::Sites {
    fn subscribe(&self) -> watch::Receiver<SitesSnapshot> {
        self.subscribe().snapshots
    }

    fn inspect(&self, source: PathBuf) -> PortFuture<'_, SiteInspection> {
        Box::pin(async move { Ok(self.inspect(source).await?) })
    }
    fn prepare(
        &self,
        site: SiteId,
        id: DeploymentId,
        source: PathBuf,
    ) -> PortFuture<'_, DeploymentInfo> {
        Box::pin(async move {
            Ok(self
                .prepare_deployment_with_id(site, id, source)
                .await?
                .wait()
                .await?)
        })
    }
    fn cancel(&self, id: OperationId) -> PortFuture<'_, ()> {
        Box::pin(async move { Ok(self.cancel_deployment(id).await?) })
    }
    fn list(&self) -> PortFuture<'_, Vec<DeploymentId>> {
        Box::pin(async move { Ok(self.list_deployments().await?) })
    }
    fn status(&self, id: DeploymentId) -> PortFuture<'_, DeploymentStatus> {
        Box::pin(async move { Ok(self.deployment_status(id).await?) })
    }
    fn remove(&self, id: DeploymentId) -> PortFuture<'_, ()> {
        Box::pin(async move { Ok(self.remove_deployment(id).await?) })
    }
    fn export(&self, id: DeploymentId, target: PathBuf) -> PortFuture<'_, ()> {
        Box::pin(async move { Ok(self.export_deployment(id, target).await?) })
    }
    fn start(&self, request: StartSite) -> PortFuture<'_, SiteRun> {
        Box::pin(async move { Ok(self.start_site(request).await?) })
    }
    fn activate(&self, run: RunId, id: DeploymentId) -> PortFuture<'_, SiteRun> {
        Box::pin(async move { Ok(self.activate_deployment(run, id).await?) })
    }
    fn stop(&self, run: RunId) -> PortFuture<'_, ()> {
        Box::pin(async move { Ok(self.stop_site(run).await?) })
    }
}
