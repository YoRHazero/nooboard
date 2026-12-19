use super::config::{CopyRef, SiteConfig};
use crate::{
    contracts::sites::{DeploymentId, DeploymentProgress, SiteId, SiteRun},
    publish::Revised,
};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum SitesAvailability {
    #[default]
    Disabled,
    Unavailable,
    Ready,
    Unconfirmed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum SiteIssueKind {
    Repository,
    Configuration,
    Unconfirmed,
    Unregistered,
    InvalidDeployment,
    MissingAssets,
    PortInUse,
    StartFailed,
    ActivationPending,
    CleanupFailed,
    EngineStopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct SiteIssue {
    pub site_id: Option<SiteId>,
    pub deployment_id: Option<DeploymentId>,
    pub kind: SiteIssueKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SiteView {
    pub config: SiteConfig,
    pub run: Option<SiteRun>,
}

/// Returned after the configuration has committed, even if starting or
/// switching the live listener still needs attention.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SiteChange {
    pub site_id: SiteId,
    pub run: Option<SiteRun>,
    pub issue: Option<SiteIssueKind>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SitesWorkspaceSnapshot {
    pub availability: SitesAvailability,
    pub revision: u64,
    pub sites: Vec<SiteView>,
    pub operations: Vec<DeploymentProgress>,
    pub reclaim: Vec<CopyRef>,
    pub issues: Vec<SiteIssue>,
    pub closing: bool,
}

impl Revised for SitesWorkspaceSnapshot {
    fn revision_mut(&mut self) -> &mut u64 {
        &mut self.revision
    }
}
