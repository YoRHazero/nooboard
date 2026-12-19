use super::{DeploymentId, RunId, SiteId};
use std::net::SocketAddr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutingMode {
    #[default]
    Static,
    #[serde(rename = "spa")]
    SinglePageApplication,
}

#[derive(Clone, Debug)]
pub struct StartSite {
    pub site_id: SiteId,
    pub deployment_id: DeploymentId,
    /// Zero asks the OS to choose a free port while binding.
    pub port: u16,
    pub routing: RoutingMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum RunState {
    Running,
    Stopping,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct SiteRun {
    pub id: RunId,
    pub site_id: SiteId,
    pub deployment_id: DeploymentId,
    pub address: SocketAddr,
    pub routing: RoutingMode,
    pub state: RunState,
}
