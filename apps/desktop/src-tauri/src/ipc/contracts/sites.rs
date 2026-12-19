use super::*;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SiteSettings {
    pub name: String,
    pub description: String,
    pub port: Option<u16>,
    pub spa: bool,
    pub auto_start: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    content = "data",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum SiteAction {
    Pick,
    Discard {
        token: String,
    },
    Create {
        token: String,
        settings: SiteSettings,
        #[serde(rename = "startNow")]
        start_now: bool,
    },
    Update {
        site: String,
        settings: SiteSettings,
    },
    Redeploy {
        site: String,
        token: String,
    },
    Cancel {
        operation: String,
    },
    Start {
        site: String,
    },
    Open {
        site: String,
    },
    Stop {
        run: String,
    },
    Export {
        site: String,
        folder: String,
    },
    Delete {
        site: String,
    },
    Retry,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SiteSource {
    pub token: String,
    pub folder: String,
    pub title: Option<String>,
    pub files: String,
    pub bytes: String,
    pub missing: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum SiteResult {
    Selected(SiteSource),
    Changed {
        site: String,
        issue: Option<SiteIssueKind>,
    },
    Dismissed,
    Done,
}

core_enum!(SitesAvailability {
    Disabled,
    Unavailable,
    Ready,
    Unconfirmed
});
core_enum!(SiteIssueKind {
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
});
core_enum!(SitePhase {
    Inspecting,
    Copying,
    Validating,
    Finalizing
});

#[derive(Clone, Serialize, JsonSchema)]
pub struct SiteNotice {
    pub site: Option<String>,
    pub kind: SiteIssueKind,
}

#[derive(Clone, Serialize, JsonSchema)]
pub struct SiteImport {
    pub id: String,
    pub site: String,
    pub phase: SitePhase,
    pub copied: String,
    pub total: String,
}

#[derive(Clone, Serialize, JsonSchema)]
pub struct SiteListener {
    pub id: String,
    pub address: String,
    pub stopping: bool,
}

#[derive(Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HostedSite {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub port: Option<u16>,
    pub spa: bool,
    pub auto_start: bool,
    pub deployed_at: String,
    pub run: Option<SiteListener>,
}

#[derive(Clone, Serialize, JsonSchema)]
pub struct SitesView {
    pub availability: SitesAvailability,
    pub sites: Vec<HostedSite>,
    pub operations: Vec<SiteImport>,
    pub issues: Vec<SiteNotice>,
    pub closing: bool,
}
