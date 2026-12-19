use crate::features::clipboard::domain::model::{content_stage, delivery, transfer_key};
use crate::{
    configuration::domain::model::Configuration,
    features::clipboard::application::state::SyncState,
    features::devices::application::state::DeviceState,
    features::history::application::state::HistoryState, *,
};
use nooboard_network::NetworkStatus;
pub(crate) struct Inputs<'a> {
    pub sites: &'a crate::sites::SitesWorkspaceSnapshot,
    pub configuration: &'a Configuration,
    pub devices: &'a DeviceState,
    pub sync: &'a SyncState,
    pub history: &'a HistoryState,
    pub network: &'a NetworkStatus,
    pub startup: &'a Settings,
    pub terminal: &'a crate::terminal::TerminalWorkspaceSnapshot,
}
pub(crate) fn assemble(
    input: Inputs<'_>,
    session: &str,
    revision: u64,
    state: AppState,
) -> AppSnapshot {
    let Inputs {
        configuration: c,
        devices: d,
        sync: s,
        history: h,
        network: n,
        startup,
        terminal,
        sites,
    } = input;
    let name = |id: &str| {
        c.peers
            .get(id)
            .map_or_else(|| id.to_owned(), |p| p.trusted.identity.device_name.clone())
    };
    let transfers = s
        .operations
        .iter()
        .filter(|op| op.kind.is_none())
        .filter_map(|op| {
            let mut targets = Vec::with_capacity(op.deliveries.len());
            let mut observed = false;
            for (peer, retained) in &op.deliveries {
                let result = n
                    .transfers
                    .iter()
                    .find(|r| op.matches(r) && &r.peer == peer)
                    .map(|r| delivery(r.stage, r.error))
                    .or(*retained);
                observed |= result.is_some();
                targets.push(Delivery {
                    noob_id: peer.clone(),
                    device_name: name(peer),
                    state: result.unwrap_or(DeliveryState::Unconfirmed),
                });
            }
            observed.then(|| Transfer {
                id: op.id.clone(),
                automatic: op.automatic,
                bytes: op.bytes,
                targets,
            })
        })
        .collect::<Vec<_>>();
    let content_transfers = n
        .transfers
        .iter()
        .filter_map(|row| {
            let op = s.operations.iter().find(|op| op.matches(row))?;
            let kind = op.kind?;
            let packing = row
                .packing
                .filter(|_| row.stage == nooboard_network::TransferStage::Preparing);
            Some(ContentTransfer {
                key: transfer_key(row),
                image_revision: op.image_revision,
                id: row.id.clone(),
                peer: row.peer.clone(),
                device_name: name(&row.peer),
                incoming: row.incoming,
                kind,
                names: op.names.clone(),
                total_bytes: row.total_bytes,
                completed_bytes: row.completed_bytes,
                prepared_files: packing.map(|p| p.files),
                prepared_bytes: packing.map_or(0, |p| p.bytes),
                stage: content_stage(row.stage),
                error: if row.incoming
                    && s.application_failures
                        .contains(&(row.id.clone(), row.peer.clone()))
                {
                    Some(TransferFailure::Clipboard)
                } else {
                    row.error.map(transfer_failure)
                },
                saved_paths: row.saved_paths.clone(),
                at_ms: op.at_ms,
            })
        })
        .collect();
    let peers = c
        .peers
        .iter()
        .map(|(id, p)| {
            let live = n.connections.iter().find(|v| &v.peer == id);
            PeerStatus {
                noob_id: id.clone(),
                device_name: p.trusted.identity.device_name.clone(),
                fingerprint: p.trusted.identity.fingerprint.clone(),
                settings: p.settings.clone(),
                online: live.is_some_and(|v| v.connected),
                saved_address: p.trusted.addresses.first().map(ToString::to_string),
                connection_address: live
                    .filter(|v| v.connected)
                    .and_then(|v| v.peer_address)
                    .map(|address| address.to_string()),
                accepting: live.is_some_and(|v| v.accepting),
                connection_state: peer_connection_state(
                    live.is_some_and(|v| v.connected),
                    c.settings.paused || live.is_some_and(|v| v.paused),
                    n.nearby.iter().any(|v| &v.noob_id == id),
                    live.is_some_and(|v| v.unpaired_notice.is_some()),
                ),
                paused: live.is_some_and(|v| v.paused),
                unpaired_notice: live.and_then(|v| v.unpaired_notice),
            }
        })
        .collect();
    let fault = s
        .fault
        .as_ref()
        .or(d.fault.as_ref())
        .or(h.error.as_ref())
        .map(|message| Fault {
            sequence: revision,
            peer: None,
            message: message.clone(),
        });
    AppSnapshot {
        terminal: terminal.clone(),
        sites: sites.clone(),
        session: session.into(),
        revision,
        history_revision: h.revision,
        status: Status {
            state,
            restart_required: c.settings.device_name != startup.device_name
                || c.settings.listen_address != startup.listen_address
                || c.settings.pairing_listen_address != startup.pairing_listen_address,
            configuration_revision: c.revision,
            effective_revision: s.effective_revision.min(d.effective_revision),
            noob_id: n.identity.id.clone(),
            fingerprint: n.identity.fingerprint.clone(),
            listen_address: n.listen_address.to_string(),
            settings: c.settings.clone(),
            peers,
            manual_targets: c.manual_targets.clone(),
            transfers,
        },
        content_transfers,
        local_network: d.local.clone(),
        onboarding: d.onboarding.clone(),
        current: s.current.clone(),
        activities: s.activities.iter().cloned().collect(),
        fault,
    }
}

fn transfer_failure(error: nooboard_network::ErrorKind) -> TransferFailure {
    use nooboard_network::ErrorKind;
    match error {
        ErrorKind::Directory => TransferFailure::Directory,
        ErrorKind::FileIo => TransferFailure::Io,
        ErrorKind::ArchiveLink => TransferFailure::ArchiveLink,
        ErrorKind::ArchiveName => TransferFailure::ArchiveName,
        ErrorKind::ArchiveEntry => TransferFailure::ArchiveEntry,
        ErrorKind::ArchiveLocation => TransferFailure::ArchiveLocation,
        ErrorKind::TooLarge => TransferFailure::TooLarge,
        ErrorKind::SourceChanged => TransferFailure::SourceChanged,
        ErrorKind::Integrity => TransferFailure::Integrity,
        ErrorKind::Unavailable | ErrorKind::Stopped => TransferFailure::Offline,
        ErrorKind::Timeout => TransferFailure::Timeout,
        ErrorKind::Busy => TransferFailure::Busy,
        ErrorKind::Cancelled => TransferFailure::Cancelled,
        ErrorKind::InvalidInput => TransferFailure::Unsupported,
        _ => TransferFailure::Protocol,
    }
}

fn peer_connection_state(
    connected: bool,
    paused: bool,
    discovered: bool,
    unpaired: bool,
) -> PeerConnectionState {
    if connected {
        if paused {
            PeerConnectionState::Paused
        } else {
            PeerConnectionState::Connected
        }
    } else if !discovered {
        PeerConnectionState::Offline
    } else if unpaired {
        PeerConnectionState::Unpaired
    } else {
        PeerConnectionState::Unconnected
    }
}
