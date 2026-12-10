//! Local interface addresses suitable for both pairing and subsequent synchronization.
use super::LocalAddress;
use if_addrs::Interface;
use std::net::{IpAddr, SocketAddr};

/// Only report active addresses covered by both listeners. These are candidates,
/// not a reachability check: the remote machine still needs a route and firewall access.
pub fn pairing_addresses(
    pairing: SocketAddr,
    sync: SocketAddr,
) -> std::io::Result<Vec<LocalAddress>> {
    Ok(select(if_addrs::get_if_addrs()?, pairing, sync))
}

fn covers(listener: SocketAddr, ip: IpAddr) -> bool {
    // IPv4 listeners do not accept IPv6. Be conservative for IPv6 listeners too:
    // dual-stack behavior differs between platforms and socket configurations.
    listener.is_ipv4() == ip.is_ipv4() && (listener.ip().is_unspecified() || listener.ip() == ip)
}

fn select(interfaces: Vec<Interface>, pairing: SocketAddr, sync: SocketAddr) -> Vec<LocalAddress> {
    let mut addresses: Vec<_> = interfaces
        .into_iter()
        .filter(|interface| {
            let ip = interface.ip();
            interface.is_oper_up()
                && !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.is_multicast()
                // An IPv6 link-local address needs the remote machine's scope ID,
                // which cannot be supplied by this machine as a copyable endpoint.
                && !matches!(ip, IpAddr::V6(v6) if v6.is_unicast_link_local())
                && !matches!(ip, IpAddr::V4(v4) if v4.is_broadcast())
                && covers(pairing, ip)
                && covers(sync, ip)
        })
        .map(|interface| LocalAddress {
            ip: interface.ip(),
            pairing_address: SocketAddr::new(interface.ip(), pairing.port()),
            interface: interface.name,
        })
        .collect();
    addresses.sort_by(|a, b| (&a.ip, &a.interface).cmp(&(&b.ip, &b.interface)));
    addresses.dedup_by_key(|address| address.ip);
    addresses
}
