use crate::contracts::{PortFuture, terminal::SshAddressSource};
use std::net::SocketAddr;
pub(crate) trait DeviceAddressPort: Send + Sync {
    fn resolve(
        &self,
        address: SshAddressSource,
        port: u16,
    ) -> PortFuture<'_, (SocketAddr, Vec<SocketAddr>)>;
}
