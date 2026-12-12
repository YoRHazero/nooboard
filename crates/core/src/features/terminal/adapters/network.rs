use crate::{
    Error,
    contracts::{PortFuture, terminal::*},
    features::terminal::ports::devices::DeviceAddressPort,
};
use std::net::SocketAddr;
pub(crate) struct DeviceAddressAdapter(pub nooboard_network::Network);
fn unavailable() -> Error {
    TerminalError::new(
        TerminalErrorKind::AddressUnavailable,
        "SSH target has no currently available address",
    )
    .into()
}
fn candidates(
    addresses: impl Iterator<Item = SocketAddr>,
    port: u16,
) -> crate::Result<(SocketAddr, Vec<SocketAddr>)> {
    let mut addresses = addresses
        .filter(|a| !a.ip().is_unspecified() && !a.ip().is_multicast())
        .map(|mut a| {
            a.set_port(port);
            a
        });
    let first = addresses.next().ok_or_else(unavailable)?;
    let mut rest = Vec::new();
    for address in addresses {
        if address != first && !rest.contains(&address) {
            rest.push(address);
            if rest.len() == 15 {
                break;
            }
        }
    }
    Ok((first, rest))
}
impl DeviceAddressPort for DeviceAddressAdapter {
    fn resolve(
        &self,
        source: SshAddressSource,
        port: u16,
    ) -> PortFuture<'_, (SocketAddr, Vec<SocketAddr>)> {
        Box::pin(async move {
            match source {
                SshAddressSource::Host(host) => {
                    let addresses = tokio::net::lookup_host((host.as_str(), port))
                        .await
                        .map_err(|_| unavailable())?;
                    candidates(addresses, port)
                }
                SshAddressSource::Device(id) => {
                    let state = self.0.status();
                    let live = state
                        .connections
                        .iter()
                        .filter(|p| p.peer == id.0 && p.connected)
                        .filter_map(|p| p.peer_address);
                    let nearby = state
                        .nearby
                        .iter()
                        .filter(|p| p.noob_id == id.0)
                        .flat_map(|p| &p.addresses)
                        .filter_map(|s| s.parse().ok());
                    candidates(live.chain(nearby), port)
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefer_live_ip_and_deduplicate_after_replacing_the_sync_port() {
        let endpoints = [
            "192.168.1.8:52517",
            "10.1.1.2:24817",
            "192.168.1.8:24817",
            "[fe80::1%3]:24817",
        ];
        let (first, rest) =
            candidates(endpoints.into_iter().map(|a| a.parse().unwrap()), 2222).unwrap();
        assert_eq!(first.to_string(), "192.168.1.8:2222");
        assert_eq!(
            rest.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["10.1.1.2:2222", "[fe80::1%3]:2222"]
        );
    }
}
