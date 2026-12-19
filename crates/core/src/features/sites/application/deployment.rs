use super::runtime::{Finished, Runtime};
use crate::{
    Error, Result,
    clock::now_ms,
    contracts::sites::*,
    features::sites::domain::{
        config::{CopyRef, SiteConfig},
        inputs::{CreateSite, SitePatch},
        views::{SiteChange, SiteIssueKind},
    },
    message::Reply,
};
use std::path::PathBuf;

pub(super) struct Pending {
    pub config: SiteConfig,
    start_now: bool,
    reply: Reply<SiteChange>,
}

impl Runtime {
    pub(super) async fn create(&mut self, input: CreateSite, reply: Reply<SiteChange>) {
        let config = SiteConfig::new(&input, now_ms());
        self.begin(config, input.source, input.start_now, reply)
            .await;
    }

    pub(super) async fn redeploy(
        &mut self,
        site: SiteId,
        source: PathBuf,
        reply: Reply<SiteChange>,
    ) {
        let mut config = match self.stable(site) {
            Ok(config) => config,
            Err(error) => return self.answer(reply, Err(error)),
        };
        config.deployment_id = DeploymentId::new();
        self.begin(config, source, false, reply).await;
    }

    async fn begin(
        &mut self,
        config: SiteConfig,
        source: PathBuf,
        start_now: bool,
        reply: Reply<SiteChange>,
    ) {
        if let Err(error) = self.reserve(&config).await {
            return self.answer(reply, Err(error));
        }
        let copy = config.copy();
        self.pending.insert(
            config.id,
            Pending {
                config,
                start_now,
                reply,
            },
        );
        self.publish();
        let engine = self.engine.clone();
        self.tasks.spawn(async move {
            let result = engine
                .prepare(copy.site_id, copy.deployment_id, source)
                .await;
            Finished::Prepared(copy, result)
        });
    }

    async fn reserve(&mut self, config: &SiteConfig) -> Result<()> {
        self.admit(config.id)?;
        self.check_port(config.id, config.port)?;
        let mut staged = self.store.current.clone();
        staged.reclaim.push(config.copy());
        let mut after = staged.clone();
        after.select(config.clone());
        self.store.validate(&after)?;
        if !matches!(
            self.engine.status(config.deployment_id).await?,
            DeploymentStatus::Missing
        ) {
            return Err(SitesError::DeploymentConflict.into());
        }
        self.store.commit(staged).await
    }

    pub(super) async fn complete_import(&mut self, copy: CopyRef, result: Result<DeploymentInfo>) {
        let Some(pending) = self.pending.remove(&copy.site_id) else {
            return;
        };
        if self.stop.is_cancelled() {
            return self.answer(pending.reply, Err(Error::Stopped));
        }
        let result = match result {
            Ok(info)
                if info.site_id == copy.site_id
                    && info.id == copy.deployment_id
                    && pending.config.copy() == copy =>
            {
                self.commit_import(pending.config, pending.start_now, info)
                    .await
            }
            Ok(_) | Err(Error::Sites(SitesError::DeploymentConflict)) => {
                // Never treat someone else's copy as an interrupted import.
                self.issue(None, Some(copy.deployment_id), SiteIssueKind::Unregistered);
                let mut next = self.store.current.clone();
                next.forget(copy);
                self.store
                    .commit(next)
                    .await
                    .and(Err(SitesError::DeploymentConflict.into()))
            }
            Err(e) => Err(e),
        };
        self.schedule_cleanup(Some(copy.site_id)).await;
        self.answer(pending.reply, result);
    }

    async fn commit_import(
        &mut self,
        mut config: SiteConfig,
        start_now: bool,
        info: DeploymentInfo,
    ) -> Result<SiteChange> {
        let site = config.id;
        self.admit(site)?;
        if !self.store.current.reclaim.contains(&config.copy()) {
            return Err(Error::Configuration);
        }
        config.deployed_at_ms = now_ms();
        // Rebase onto the latest document. Other sites may have finished while copying.
        let mut next = self.store.current.clone();
        next.select(config.clone());
        self.store.commit(next).await?;
        self.clear_selection_issues(site);
        self.record_warnings(&info);
        let issue = if self.stop.is_cancelled() {
            Some(SiteIssueKind::ActivationPending)
        } else if self.run_for(site).is_some() {
            self.apply_selection(&config)
                .await
                .err()
                .map(|_| SiteIssueKind::ActivationPending)
        } else if start_now {
            self.start(site)
                .await
                .err()
                .map(|e| super::lifecycle::start_issue(&e))
        } else {
            None
        };
        Ok(self.change(site, issue))
    }

    pub(super) async fn update(&mut self, site: SiteId, patch: SitePatch) -> Result<SiteChange> {
        self.admit(site)?;
        let current = self.store.current.site(site)?;
        let config = current.patched(patch);
        if self.run_for(site).is_some()
            && (current.port != config.port || current.routing != config.routing)
        {
            return Err(Error::Busy);
        }
        self.check_port(site, config.port)?;
        let mut next = self.store.current.clone();
        next.select(config);
        self.store.commit(next).await?;
        Ok(self.change(site, None))
    }

    pub(super) async fn delete(&mut self, site: SiteId) -> Result<SiteChange> {
        self.admit(site)?;
        let mut next = self.store.current.clone();
        next.delete(site)?;
        if let Some(run) = self.run_for(site) {
            self.engine.stop(run.id).await?;
        }
        if self.stop.is_cancelled() {
            return Err(Error::Stopped);
        }
        self.store.commit(next).await?;
        self.clear_selection_issues(site);
        self.schedule_cleanup(Some(site)).await;
        Ok(self.change(site, None))
    }

    fn stable(&self, site: SiteId) -> Result<SiteConfig> {
        self.admit(site)?;
        let current = self.store.current.site(site)?;
        if self
            .run_for(site)
            .is_some_and(|r| r.deployment_id != current.deployment_id)
        {
            return Err(Error::Busy);
        }
        Ok(current.clone())
    }

    pub(super) async fn export_target(&mut self, site: SiteId) -> Result<DeploymentId> {
        // The file service exports by deployment ID. Verify the persisted
        // ownership here even for a stopped site with a damaged configuration.
        let config = self.stable(site)?;
        self.verify(&config).await?;
        Ok(config.deployment_id)
    }
}
