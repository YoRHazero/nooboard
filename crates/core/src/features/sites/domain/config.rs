use super::inputs::{CreateSite, SitePatch};
use crate::{
    Error, Result,
    contracts::sites::{DeploymentId, RoutingMode, SiteId},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteConfig {
    pub id: SiteId,
    pub name: String,
    pub description: Option<String>,
    pub deployment_id: DeploymentId,
    pub port: Option<u16>,
    pub routing: RoutingMode,
    pub auto_start: bool,
    pub created_at_ms: i64,
    pub deployed_at_ms: i64,
}

impl SiteConfig {
    pub(crate) fn new(input: &CreateSite, now: i64) -> Self {
        Self {
            id: SiteId::new(),
            name: input.name.trim().to_owned(),
            description: input.description.clone(),
            deployment_id: DeploymentId::new(),
            port: input.port,
            routing: input.routing,
            auto_start: input.auto_start,
            created_at_ms: now,
            deployed_at_ms: now,
        }
    }

    pub(crate) fn patched(&self, patch: SitePatch) -> Self {
        Self {
            name: patch
                .name
                .map(|name| name.trim().to_owned())
                .unwrap_or_else(|| self.name.clone()),
            description: patch
                .description
                .unwrap_or_else(|| self.description.clone()),
            routing: patch.routing.unwrap_or(self.routing),
            port: patch.port.unwrap_or(self.port),
            auto_start: patch.auto_start.unwrap_or(self.auto_start),
            ..self.clone()
        }
    }

    pub(crate) fn copy(&self) -> CopyRef {
        CopyRef {
            site_id: self.id,
            deployment_id: self.deployment_id,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyRef {
    pub site_id: SiteId,
    pub deployment_id: DeploymentId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Catalog {
    pub version: u32,
    pub revision: u64,
    pub sites: Vec<SiteConfig>,
    pub reclaim: Vec<CopyRef>,
    pub retired_ports: Vec<u16>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            version: 1,
            revision: 0,
            sites: vec![],
            reclaim: vec![],
            retired_ports: vec![],
        }
    }
}

impl Catalog {
    pub fn validate(&self) -> Result<()> {
        let mut sites = BTreeSet::new();
        let mut copies = BTreeSet::new();
        let mut ports = BTreeSet::new();
        if self.version != 1
            || self
                .retired_ports
                .iter()
                .any(|&p| p == 0 || !ports.insert(p))
            || self.reclaim.iter().any(|r| !copies.insert(r.deployment_id))
        {
            return Err(Error::Configuration);
        }
        for item in &self.sites {
            if item.name.trim().is_empty()
                || item.created_at_ms < 0
                || item.deployed_at_ms < 0
                || !sites.insert(item.id)
                || !copies.insert(item.deployment_id)
                || item.port.is_some_and(|p| p == 0 || !ports.insert(p))
            {
                return Err(Error::Configuration);
            }
        }
        Ok(())
    }

    pub fn site(&self, id: SiteId) -> Result<&SiteConfig> {
        self.sites
            .iter()
            .find(|s| s.id == id)
            .ok_or(Error::NotFound)
    }

    pub fn selected(&self, id: DeploymentId) -> bool {
        self.sites.iter().any(|s| s.deployment_id == id)
    }

    pub fn forget(&mut self, copy: CopyRef) {
        self.reclaim.retain(|entry| *entry != copy);
    }

    /// Install the selection and transfer cleanup responsibility in one document.
    pub fn select(&mut self, next: SiteConfig) {
        self.forget(next.copy());
        if let Some(port) = next.port {
            self.retired_ports.retain(|p| *p != port);
        }
        if let Some(current) = self.sites.iter_mut().find(|s| s.id == next.id) {
            if current.deployment_id != next.deployment_id {
                self.reclaim.push(current.copy());
            }
            if current.port != next.port {
                self.retired_ports.extend(current.port);
            }
            *current = next;
        } else {
            self.sites.push(next);
        }
    }

    pub fn delete(&mut self, id: SiteId) -> Result<()> {
        let i = self
            .sites
            .iter()
            .position(|site| site.id == id)
            .ok_or(Error::NotFound)?;
        let site = self.sites.remove(i);
        self.reclaim.push(site.copy());
        self.retired_ports.extend(site.port);
        Ok(())
    }
}
