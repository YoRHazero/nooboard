use super::runtime::{Finished, Runtime};
use crate::{
    Error, Result,
    contracts::sites::*,
    features::sites::domain::{
        config::{CopyRef, SiteConfig},
        views::{SiteIssueKind, SitesAvailability},
    },
};

impl Runtime {
    pub(super) fn clear_selection_issues(&mut self, site: SiteId) {
        self.issues
            .retain(|p| p.site_id != Some(site) || p.kind == SiteIssueKind::CleanupFailed);
    }

    pub(super) fn record_warnings(&mut self, info: &DeploymentInfo) {
        if !info.inspection.missing_assets.is_empty() {
            self.issue(
                Some(info.site_id),
                Some(info.id),
                SiteIssueKind::MissingAssets,
            );
        }
    }

    pub(super) async fn verify(&mut self, config: &SiteConfig) -> Result<()> {
        let result = self.engine.status(config.deployment_id).await;
        match result {
            Ok(DeploymentStatus::Available(info)) if info.site_id == config.id => {
                self.issues.retain(|p| {
                    p.site_id != Some(config.id) || p.kind != SiteIssueKind::InvalidDeployment
                });
                self.record_warnings(&info);
                Ok(())
            }
            _ => {
                self.issue(
                    Some(config.id),
                    Some(config.deployment_id),
                    SiteIssueKind::InvalidDeployment,
                );
                Err(Error::Configuration)
            }
        }
    }

    pub(super) async fn recover(&mut self) -> Result<()> {
        let initial = self.store.availability == SitesAvailability::Unavailable;
        if self.store.ready().is_err()
            && let Err(error) = self.store.reload().await
        {
            self.issue(None, None, SiteIssueKind::Configuration);
            return Err(error);
        }
        let copies = match self.engine.list().await {
            Ok(copies) => copies,
            Err(error) => {
                self.store.availability = SitesAvailability::Unavailable;
                self.issue(None, None, SiteIssueKind::Repository);
                return Err(error);
            }
        };
        self.issues.retain(|p| {
            matches!(
                p.kind,
                SiteIssueKind::CleanupFailed
                    | SiteIssueKind::StartFailed
                    | SiteIssueKind::PortInUse
            )
        });
        for id in copies {
            if !self.store.current.selected(id)
                && !self
                    .store
                    .current
                    .reclaim
                    .iter()
                    .any(|copy| copy.deployment_id == id)
            {
                self.issue(None, Some(id), SiteIssueKind::Unregistered);
            }
        }
        let sites = self.store.current.sites.clone();
        for site in &sites {
            if self.stop.is_cancelled() {
                return Err(Error::Stopped);
            }
            if self.pending.contains_key(&site.id) {
                continue;
            }
            let _ = self.verify(site).await;
        }
        for site in sites {
            if self.store.ready().is_err() || self.stop.is_cancelled() {
                break;
            }
            if self.pending.contains_key(&site.id) || self.invalid(site.id) {
                continue;
            }
            if self.run_for(site.id).is_some() {
                let _ = self.apply_selection(&site).await;
            } else if initial && site.auto_start {
                let _ = self.start(site.id).await;
            }
        }
        self.schedule_cleanup(None).await;
        self.store.ready()
    }

    fn invalid(&self, site: SiteId) -> bool {
        self.issues.iter().any(|issue| {
            issue.site_id == Some(site) && issue.kind == SiteIssueKind::InvalidDeployment
        })
    }

    /// Only named, committed cleanup obligations are eligible. Directory
    /// differences, absent listeners and event delivery never authorize removal.
    pub(super) async fn schedule_cleanup(&mut self, site: Option<SiteId>) {
        for copy in self.store.current.reclaim.clone() {
            if self.stop.is_cancelled() || self.store.ready().is_err() {
                break;
            }
            let id = copy.deployment_id;
            if site.is_some_and(|s| s != copy.site_id)
                || self.pending.contains_key(&copy.site_id)
                || self.cleaning.contains(&id)
                || self.store.current.selected(id)
                || self.invalid(copy.site_id)
                || self
                    .live
                    .borrow()
                    .runs
                    .iter()
                    .any(|r| r.deployment_id == id)
                || self
                    .issues
                    .iter()
                    .any(|i| i.kind == SiteIssueKind::Unregistered && i.deployment_id == Some(id))
            {
                continue;
            }
            match self.engine.status(id).await {
                Ok(
                    DeploymentStatus::Available(DeploymentInfo { site_id, .. })
                    | DeploymentStatus::RemovalFailed(site_id),
                ) if site_id == copy.site_id => {
                    self.cleaning.insert(id);
                    let engine = self.engine.clone();
                    self.tasks
                        .spawn(async move { Finished::Removed(copy, engine.remove(id).await) });
                }
                Ok(DeploymentStatus::Missing) => self.complete_cleanup(copy, Ok(())).await,
                Ok(DeploymentStatus::Removing | DeploymentStatus::Preparing(_)) => {}
                _ => self.issue(Some(copy.site_id), Some(id), SiteIssueKind::CleanupFailed),
            }
        }
    }

    pub(super) async fn complete_cleanup(&mut self, copy: CopyRef, result: Result<()>) {
        self.cleaning.remove(&copy.deployment_id);
        if self.stop.is_cancelled() {
            return;
        }
        let result = match result {
            Ok(()) => {
                let mut next = self.store.current.clone();
                next.forget(copy);
                self.store.commit(next).await
            }
            error => error,
        };
        if result.is_err() {
            self.issue(
                Some(copy.site_id),
                Some(copy.deployment_id),
                SiteIssueKind::CleanupFailed,
            );
        } else {
            self.issues.retain(|i| {
                i.kind != SiteIssueKind::CleanupFailed
                    || i.deployment_id != Some(copy.deployment_id)
            });
        }
        self.publish();
    }
}
