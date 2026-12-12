use crate::{error::ErrorKind, peers::PublicIdentity};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PairingId(pub(crate) String);
impl PairingId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct PairingStatus {
    pub id: PairingId,
    pub peer: Option<PublicIdentity>,
    pub incoming: bool,
    pub stage: Stage,
    pub code: Option<String>,
    pub attempts_left: u8,
    /// Unix milliseconds for the active phase, zero before a timed phase.
    pub expires_at_ms: i64,
    pub error: Option<ErrorKind>,
}
impl std::fmt::Debug for PairingStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingStatus")
            .field("id", &self.id)
            .field("stage", &self.stage)
            .field("incoming", &self.incoming)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub enum Stage {
    Requesting,
    AwaitingApproval,
    ShowingCode,
    EnteringCode,
    Verifying,
    Saving,
    Completed,
    Failed,
}
