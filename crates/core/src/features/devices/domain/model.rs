use crate::{LocalAddress, NearbyDevice, PairingStage};
use serde::Serialize;
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub enum PairingError {
    Protocol,
    Code,
    Timeout,
    Rejected,
    Cancelled,
    Attempts,
    Disconnected,
    Busy,
    Storage,
    Connect,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub enum PairingFailure {
    IdentityChanged,
    IncorrectCode { remaining: u8 },
    Storage,
    Network(PairingError),
}
#[derive(Clone, Serialize, PartialEq, Eq)]
pub struct PairingSession {
    pub id: String,
    pub incoming: bool,
    pub device_name: String,
    pub noob_id: Option<String>,
    pub stage: PairingStage,
    pub code: Option<String>,
    pub expires_at_ms: i64,
    pub attempts_left: u8,
    pub error: Option<PairingFailure>,
}
impl PairingSession {
    pub fn active(&self) -> bool {
        !pairing_ended(self.stage)
    }
}
pub(crate) fn pairing_ended(stage: PairingStage) -> bool {
    matches!(stage, PairingStage::Completed | PairingStage::Failed)
}
#[derive(Clone, Serialize, Default, PartialEq, Eq)]
pub struct OnboardingSnapshot {
    pub nearby: Vec<NearbyDevice>,
    pub pairing_address: String,
    pub discovery_error: Option<String>,
    pub session: Option<PairingSession>,
}
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
pub struct LocalNetwork {
    pub sync_port: u16,
    pub pairing_port: u16,
    pub addresses: Vec<LocalAddress>,
    pub error: Option<String>,
}
#[cfg(any(test, feature = "diagnostics"))]
#[derive(Clone)]
pub struct PeerFixture {
    pub noob_id: String,
    pub certificate: Vec<u8>,
    pub confirmed_fingerprint: String,
    pub device_name: String,
    pub address: Option<String>,
}
