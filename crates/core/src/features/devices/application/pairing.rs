use crate::contracts::network::{ErrorKind, PairingId, TrustedPeer};
use crate::{
    Error, PairingError, PairingFailure, Result,
    configuration::{domain::change::Change, ports::settings::ConfigurationPort},
};
pub(crate) async fn verified(
    network: &dyn crate::features::devices::ports::network::NetworkPort,
    config: &dyn ConfigurationPort,
    id: PairingId,
    peer: TrustedPeer,
    expected: Option<&str>,
) -> Result<()> {
    if expected.is_some_and(|expected| expected != peer.identity.id) {
        network.complete_pairing(id, false).await?;
        return Err(Error::AlreadyPaired);
    }
    if let Err(error) = config.change(Change::SavePeer(peer)).await {
        let _ = network.complete_pairing(id, false).await;
        return Err(error);
    }
    network.complete_pairing(id, true).await?;
    Ok(())
}
pub(crate) fn failure(error: ErrorKind) -> PairingFailure {
    PairingFailure::Network(match error {
        ErrorKind::Timeout => PairingError::Timeout,
        ErrorKind::Cancelled => PairingError::Cancelled,
        ErrorKind::Busy => PairingError::Busy,
        ErrorKind::Unavailable | ErrorKind::Stopped => PairingError::Disconnected,
        _ => PairingError::Protocol,
    })
}
pub(crate) async fn trusted(
    network: &dyn crate::features::devices::ports::network::NetworkPort,
    peer: &crate::configuration::domain::model::Peer,
) -> Result<TrustedPeer> {
    let mut trusted = peer.trusted.clone();
    if let Some(address) = &peer.settings.address {
        trusted.addresses = network.resolve(address).await?;
    }
    Ok(trusted)
}

pub(super) fn discovered_addresses(
    nearby: &[crate::contracts::network::NearbyDevice],
    peer: &str,
    selected: &str,
) -> Option<Vec<std::net::SocketAddr>> {
    let device = nearby
        .iter()
        .find(|d| d.noob_id == peer && d.addresses.iter().any(|a| a == selected))?;
    device
        .addresses
        .iter()
        .map(|address| address.parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::network::NearbyDevice;

    #[test]
    fn pairing_uses_all_addresses_of_the_selected_discovery_record_only() {
        let selected = "10.0.0.1:24817";
        let second = "[fe80::1%3]:24817";
        let record = NearbyDevice {
            key: "record".into(),
            noob_id: "peer".into(),
            device_name: "peer".into(),
            addresses: vec![selected.into(), second.into()],
            sync_port: 24816,
        };
        let records = [
            NearbyDevice {
                noob_id: "other".into(),
                addresses: vec![selected.into()],
                ..record.clone()
            },
            record,
        ];
        assert_eq!(
            discovered_addresses(&records, "peer", selected),
            Some(vec![selected.parse().unwrap(), second.parse().unwrap()])
        );
        assert_eq!(discovered_addresses(&records, "peer", "manual:24817"), None);
    }
}
