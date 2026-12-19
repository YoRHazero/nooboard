use super::api::SitesWorkspace;
use crate::{
    Error, Result,
    features::sites::{domain::views::*, ports::engine::EngineOwner},
};
use tokio::{
    sync::{oneshot, watch},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

pub(crate) struct SitesFeatureService {
    pub workspace: SitesWorkspace,
    pub owner: Option<Box<dyn EngineOwner>>,
    pub task: Option<JoinHandle<()>>,
    pub frozen: Option<oneshot::Receiver<()>>,
    pub stop: CancellationToken,
}

impl SitesFeatureService {
    pub(crate) fn inactive(availability: SitesAvailability) -> Self {
        let mut snapshot = SitesWorkspaceSnapshot {
            availability,
            ..Default::default()
        };
        if availability == SitesAvailability::Unavailable {
            snapshot.issues.push(SiteIssue {
                site_id: None,
                deployment_id: None,
                kind: SiteIssueKind::Repository,
            });
        }
        Self {
            workspace: SitesWorkspace {
                inbox: None,
                views: watch::channel(snapshot).1,
            },
            owner: None,
            task: None,
            frozen: None,
            stop: CancellationToken::new(),
        }
    }

    pub(crate) async fn shutdown(&mut self) -> Result<()> {
        // Retiring copies can depend on streaming bodies. Stop the listeners
        // before waiting for the coordinator's pending jobs.
        self.stop.cancel();
        // Finish any configuration write before the engine can release its
        // repository lock. This acknowledgement never waits for file workers.
        if let Some(frozen) = &mut self.frozen {
            let _ = frozen.await;
            self.frozen = None;
        }
        if let Some(owner) = &mut self.owner {
            owner.shutdown().await?;
            self.owner = None;
        }
        if let Some(task) = self.task.as_mut() {
            let result = task.await;
            self.task = None;
            result.map_err(|_| Error::Internal)?;
        }
        Ok(())
    }

    pub(crate) async fn drain(&mut self) {
        while self.shutdown().await.is_err() {
            if self.owner.is_none() {
                return;
            }
            tokio::task::yield_now().await;
        }
    }
}

impl Drop for SitesFeatureService {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
