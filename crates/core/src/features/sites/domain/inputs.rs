use crate::contracts::sites::RoutingMode;
use std::path::PathBuf;

#[derive(Debug, Clone, Default)]
pub struct CreateSite {
    pub source: PathBuf,
    pub name: String,
    pub description: Option<String>,
    pub routing: RoutingMode,
    pub port: Option<u16>,
    pub auto_start: bool,
    pub start_now: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SitePatch {
    pub name: Option<String>,
    /// Some(None) clears the description.
    pub description: Option<Option<String>>,
    pub routing: Option<RoutingMode>,
    /// Some(None) selects automatic assignment on the next start.
    pub port: Option<Option<u16>>,
    pub auto_start: Option<bool>,
}
