use super::runtime::Runtime;
use crate::{
    Error, Result,
    contracts::sites::*,
    features::sites::domain::{config::SiteConfig, views::SiteIssueKind},
};
use std::collections::BTreeSet;

const FIRST_PORT: u16 = 5211;
const MAX_PORT_ATTEMPTS: usize = 32;

pub(super) fn start_issue(error: &Error) -> SiteIssueKind {
    match error {
        Error::Sites(SitesError::PortInUse(_)) => SiteIssueKind::PortInUse,
        _ => SiteIssueKind::StartFailed,
    }
}

impl Runtime {
    // The coordinator serializes binds and saves. Only imports can reserve
    // a configured port across messages while their file copy runs.
    pub(super) fn check_port(&self, site: SiteId, port: Option<u16>) -> Result<()> {
        if let Some(port) = port {
            if port == 0 {
                return Err(Error::Configuration);
            }
            if self
                .store
                .current
                .sites
                .iter()
                .chain(self.pending.values().map(|p| &p.config))
                .any(|other| other.id != site && other.port == Some(port))
                || self
                    .live
                    .borrow()
                    .runs
                    .iter()
                    .any(|r| r.site_id != site && r.address.port() == port)
            {
                return Err(SitesError::PortInUse(port).into());
            }
        }
        Ok(())
    }

    fn candidates(&self) -> Vec<u16> {
        let mut reserved: BTreeSet<_> = self.store.current.retired_ports.iter().copied().collect();
        reserved.extend(self.store.current.sites.iter().filter_map(|s| s.port));
        reserved.extend(self.pending.values().filter_map(|p| p.config.port));
        reserved.extend(self.live.borrow().runs.iter().map(|r| r.address.port()));
        (FIRST_PORT..=u16::MAX)
            .filter(|p| !reserved.contains(p))
            .take(MAX_PORT_ATTEMPTS)
            .collect()
    }

    pub(super) async fn start(&mut self, site: SiteId) -> Result<SiteRun> {
        self.admit(site)?;
        let config = self.store.current.site(site)?.clone();
        if self.run_for(site).is_some() {
            let run = self.apply_selection(&config).await?;
            self.schedule_cleanup(Some(site)).await;
            return Ok(run);
        }
        self.issues.retain(|p| {
            p.site_id != Some(site)
                || !matches!(
                    p.kind,
                    SiteIssueKind::PortInUse | SiteIssueKind::StartFailed
                )
        });
        let result = self.bind(config.clone()).await;
        if let Err(error) = &result {
            self.issue(Some(site), Some(config.deployment_id), start_issue(error));
        }
        result
    }

    async fn bind(&mut self, mut config: SiteConfig) -> Result<SiteRun> {
        self.verify(&config).await?;
        let candidates = config.port.map_or_else(|| self.candidates(), |p| vec![p]);
        let mut last = Error::Busy;
        for port in candidates {
            if self.stop.is_cancelled() {
                return Err(Error::Stopped);
            }
            let result = self
                .engine
                .start(StartSite {
                    site_id: config.id,
                    deployment_id: config.deployment_id,
                    port,
                    routing: config.routing,
                })
                .await;
            let run = match result {
                Err(e @ Error::Sites(SitesError::PortInUse(_))) if config.port.is_none() => {
                    last = e;
                    continue;
                }
                result => result?,
            };
            if config.port.is_none() {
                config.port = Some(run.address.port());
                let mut next = self.store.current.clone();
                next.select(config);
                if let Err(error) = self.store.commit(next).await {
                    // The provisional listener is never returned as a stable address.
                    self.engine.stop(run.id).await?;
                    return Err(error);
                }
            }
            return Ok(run);
        }
        Err(last)
    }

    pub(super) async fn apply_selection(&mut self, config: &SiteConfig) -> Result<SiteRun> {
        let run = self.run_for(config.id).ok_or(Error::NotFound)?;
        if run.state == RunState::Stopping {
            return Err(Error::Busy);
        }
        if run.deployment_id == config.deployment_id {
            return Ok(run);
        }
        let result = self.engine.activate(run.id, config.deployment_id).await;
        self.issues
            .retain(|p| p.site_id != Some(config.id) || p.kind != SiteIssueKind::ActivationPending);
        if result.is_err() {
            self.issue(
                Some(config.id),
                Some(config.deployment_id),
                SiteIssueKind::ActivationPending,
            );
        }
        result
    }

    pub(super) async fn stop_run(&mut self, id: RunId) -> Result<()> {
        let site = self
            .live
            .borrow()
            .runs
            .iter()
            .find(|r| r.id == id)
            .ok_or(Error::NotFound)?
            .site_id;
        self.engine.stop(id).await?;
        self.issues
            .retain(|p| p.site_id != Some(site) || p.kind != SiteIssueKind::ActivationPending);
        self.schedule_cleanup(Some(site)).await;
        Ok(())
    }
}
