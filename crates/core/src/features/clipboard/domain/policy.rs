use crate::configuration::domain::model::Configuration;
use crate::contracts::network::{NetworkStatus, ReceiveWindow};
use std::collections::BTreeMap;

pub(crate) fn targets(
    config: &Configuration,
    status: &NetworkStatus,
) -> BTreeMap<String, ReceiveWindow> {
    status
        .connections
        .iter()
        .filter(|peer| config.auto_send_enabled(&peer.peer))
        .filter_map(|peer| Some((peer.peer.clone(), peer.receive_window?)))
        .collect()
}
