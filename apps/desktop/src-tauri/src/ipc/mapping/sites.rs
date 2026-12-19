use crate::ipc::contracts::*;
use nooboard_core::sites as core;

macro_rules! map_enum {
    ($target:ident, $source:ident, $($name:ident),+) => {
        impl From<core::$source> for $target {
            fn from(value: core::$source) -> Self {
                match value { $(core::$source::$name => Self::$name),+ }
            }
        }
    };
}
map_enum!(
    SitesAvailability,
    SitesAvailability,
    Disabled,
    Unavailable,
    Ready,
    Unconfirmed
);
map_enum!(
    SiteIssueKind,
    SiteIssueKind,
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
    EngineStopped
);
map_enum!(
    SitePhase,
    DeploymentPhase,
    Inspecting,
    Copying,
    Validating,
    Finalizing
);

impl From<core::SiteChange> for SiteResult {
    fn from(value: core::SiteChange) -> Self {
        Self::Changed {
            site: value.site_id.to_string(),
            issue: value.issue.map(Into::into),
        }
    }
}

impl From<core::SitesWorkspaceSnapshot> for SitesView {
    fn from(value: core::SitesWorkspaceSnapshot) -> Self {
        Self {
            availability: value.availability.into(),
            closing: value.closing,
            sites: value
                .sites
                .into_iter()
                .map(|site| {
                    let c = site.config;
                    HostedSite {
                        id: c.id.to_string(),
                        name: c.name,
                        description: c.description,
                        port: c.port,
                        spa: c.routing == core::RoutingMode::SinglePageApplication,
                        auto_start: c.auto_start,
                        deployed_at: c.deployed_at_ms.to_string(),
                        run: site.run.map(|r| SiteListener {
                            id: r.id.to_string(),
                            address: format!("http://{}/", r.address),
                            stopping: r.state == core::RunState::Stopping,
                        }),
                    }
                })
                .collect(),
            operations: value
                .operations
                .into_iter()
                .map(|op| SiteImport {
                    id: op.id.to_string(),
                    site: op.site_id.to_string(),
                    phase: op.phase.into(),
                    copied: op.copied_bytes.to_string(),
                    total: op.total_bytes.to_string(),
                })
                .collect(),
            issues: value
                .issues
                .into_iter()
                .map(|i| SiteNotice {
                    site: i.site_id.map(|id| id.to_string()),
                    kind: i.kind.into(),
                })
                .collect(),
        }
    }
}
