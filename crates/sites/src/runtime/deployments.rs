use super::{Finished, Manager, Reply, blocking};
use crate::{
    backend::Deployment,
    model::*,
    subscription::{DeploymentTask, SitesEvent},
};
use std::path::PathBuf;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

pub(super) struct Import {
    pub progress: DeploymentProgress,
    stop: CancellationToken,
    completion: Reply<DeploymentInfo>,
}

impl Manager {
    pub(super) fn inspect(&mut self, path: PathBuf, reply: Reply<SiteInspection>) {
        let repository = self.repository.clone();
        let stop = self.stop.clone();
        self.tasks.spawn(async move {
            let _ = reply.send(blocking(move || repository.inspect(&path, &stop)).await);
            Finished::Background
        });
    }

    fn importing(&self, target: DeploymentId) -> Option<SiteId> {
        self.imports
            .values()
            .find(|op| op.progress.deployment_id == target)
            .map(|op| op.progress.site_id)
    }

    pub(super) fn probe(&mut self, id: DeploymentId, reply: Reply<DeploymentStatus>) {
        if let Some(site) = self.importing(id) {
            let _ = reply.send(Ok(DeploymentStatus::Preparing(site)));
            return;
        }
        if matches!(self.catalog.get(id), Err(SitesError::Busy)) {
            let _ = reply.send(Ok(DeploymentStatus::Removing));
            return;
        }
        let repository = self.repository.clone();
        self.tasks.spawn(async move {
            Finished::Probed(id, reply, blocking(move || repository.owner(id)).await)
        });
    }

    pub(super) fn status(
        &self,
        id: DeploymentId,
        owner: Result<Option<SiteId>>,
    ) -> Result<DeploymentStatus> {
        if let Some(site) = self.importing(id) {
            return Ok(DeploymentStatus::Preparing(site));
        }
        self.catalog.status(id, owner)
    }

    pub(super) fn prepare(
        &mut self,
        site: SiteId,
        target: DeploymentId,
        source: PathBuf,
    ) -> Result<DeploymentTask> {
        if self.catalog.contains(target) || self.importing(target).is_some() {
            return Err(SitesError::DeploymentConflict);
        }
        if self.imports.values().any(|op| op.progress.site_id == site) {
            return Err(SitesError::Busy);
        }
        let id = OperationId::new();
        let progress = DeploymentProgress::new(id, site, target);
        let stop = self.stop.child_token();
        let (completion, reply) = oneshot::channel();
        self.imports.insert(
            id,
            Import {
                progress: progress.clone(),
                stop: stop.clone(),
                completion,
            },
        );
        self.publish();

        let repository = self.repository.clone();
        let updates = self.progress.clone();
        self.tasks.spawn(async move {
            let result = blocking(move || {
                repository.prepare(&source, progress, &stop, |value| {
                    // Progress may coalesce. Completion never travels through this channel.
                    let _ = updates.try_send(value.clone());
                })
            })
            .await;
            Finished::Import(id, result)
        });
        Ok(DeploymentTask { id, reply })
    }

    pub(super) fn cancel(&self, id: OperationId) -> Result<()> {
        self.imports
            .get(&id)
            .ok_or(SitesError::NotFound)?
            .stop
            .cancel();
        Ok(())
    }

    pub(super) fn update_progress(&mut self, update: DeploymentProgress) {
        if let Some(op) = self.imports.get_mut(&update.id) {
            op.progress = update;
            self.publish();
        }
    }

    pub(super) fn finish_import(&mut self, id: OperationId, result: Result<Deployment>) {
        let op = self.imports.remove(&id).expect("registered import");
        let result = result.map(|deployment| {
            let info = deployment.info().clone();
            self.catalog.register(deployment);
            info
        });
        self.publish();
        self.views.notify(SitesEvent::DeploymentFinished {
            id,
            result: result.clone(),
        });
        let _ = op.completion.send(result);
    }

    pub(super) fn export(&mut self, id: DeploymentId, path: PathBuf, reply: Reply<()>) {
        let lease = match self.catalog.get(id) {
            Ok(deployment) => deployment.lease(),
            Err(error) => {
                let _ = reply.send(Err(error));
                return;
            }
        };
        let repository = self.repository.clone();
        let stop = self.stop.clone();
        self.tasks.spawn(async move {
            let _ = reply.send(blocking(move || repository.export(&lease, &path, &stop)).await);
            Finished::Background
        });
    }

    pub(super) fn remove(&mut self, id: DeploymentId, reply: Reply<()>) {
        if self.runs.values().any(|run| run.view.deployment_id == id) {
            let _ = reply.send(Err(SitesError::Busy));
            return;
        }
        let readers = match self.catalog.begin_removal(id) {
            Ok(readers) => readers,
            Err(error) => {
                let _ = reply.send(Err(error));
                return;
            }
        };
        let repository = self.repository.clone();
        self.tasks.spawn(async move {
            if let Some(deployment) = readers {
                deployment.drain().await;
            }
            Finished::Removed(id, reply, blocking(move || repository.remove(id)).await)
        });
    }

    pub(super) fn finish_removal(
        &mut self,
        id: DeploymentId,
        reply: Reply<()>,
        result: Result<()>,
    ) {
        self.catalog.finish_removal(id, &result);
        let _ = reply.send(result);
    }
}
