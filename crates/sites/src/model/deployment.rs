use super::{DeploymentId, OperationId, SiteId};

/// An unreadable or inconsistent directory returns an error, never Missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeploymentStatus {
    Preparing(SiteId),
    Available(DeploymentInfo),
    Removing,
    /// Still owned by this site, unavailable for serving, eligible for a deletion retry.
    RemovalFailed(SiteId),
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteInspection {
    pub title: Option<String>,
    pub has_favicon: bool,
    pub file_count: u64,
    pub total_bytes: u64,
    /// Local entry scripts and stylesheets referenced by index.html but absent on disk.
    /// Advisory only: a build may resolve them dynamically.
    pub missing_assets: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeploymentInfo {
    pub id: DeploymentId,
    pub site_id: SiteId,
    pub inspection: SiteInspection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum DeploymentPhase {
    Inspecting,
    Copying,
    Validating,
    Finalizing,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct DeploymentProgress {
    pub deployment_id: DeploymentId,
    pub id: OperationId,
    pub site_id: SiteId,
    pub phase: DeploymentPhase,
    pub total_files: u64,
    pub total_bytes: u64,
    pub copied_files: u64,
    pub copied_bytes: u64,
}

impl DeploymentProgress {
    pub(crate) fn new(id: OperationId, site_id: SiteId, deployment_id: DeploymentId) -> Self {
        Self {
            deployment_id,
            id,
            site_id,
            phase: DeploymentPhase::Inspecting,
            total_files: 0,
            total_bytes: 0,
            copied_files: 0,
            copied_bytes: 0,
        }
    }
}
