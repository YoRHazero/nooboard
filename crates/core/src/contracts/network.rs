// Value-only boundary; names are intentionally centralized for ports and projections.
#[allow(unused_imports)]
pub(crate) use nooboard_network::{
    ApplicationOutcome, ContentKind, Error, ErrorKind, IncomingId, LocalAddress, NearbyDevice,
    NetworkEvent, NetworkStatus, OutgoingContent, PairingId, PairingStage, PublicIdentity,
    QueuePolicy, ReceiveDecision, ReceiveWindow, ReceivedContent, Result, SendRequest,
    ServiceState, TransferId, TransferStage, TransferStatus, TrustedPeer,
};
