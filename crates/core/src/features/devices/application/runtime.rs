use super::{pairing, state::DeviceState};
use crate::contracts::network::{NetworkEvent, PairingId};
use crate::features::devices::domain::model::pairing_ended;
use crate::{
    Error, LocalNetwork, OnboardingSnapshot, PairingSession, PairingStage, PeerSettings, Result,
    configuration::{domain::change::Change, ports::settings::ConfigurationPort},
    message::Reply,
    publish::Publish,
};
use tokio::sync::{mpsc, watch};
pub(crate) enum Request {
    Refresh {
        reply: Reply<()>,
    },
    Begin {
        address: String,
        expected: Option<String>,
        reply: Reply<()>,
    },
    Accept {
        id: String,
        reply: Reply<()>,
    },
    Code {
        id: String,
        code: String,
        reply: Reply<()>,
    },
    Dismiss {
        id: String,
        reply: Reply<()>,
    },
    Unpair {
        id: String,
        reply: Reply<()>,
    },
    Configure {
        id: String,
        settings: PeerSettings,
        reply: Reply<()>,
    },
    #[cfg(any(test, feature = "diagnostics"))]
    Trust {
        fixture: crate::PeerFixture,
        reply: Reply<String>,
    },
}
pub(crate) struct Runtime {
    requests: mpsc::Receiver<Request>,
    events: mpsc::Receiver<NetworkEvent>,
    state: watch::Sender<DeviceState>,
    network: std::sync::Arc<dyn crate::features::devices::ports::network::NetworkPort>,
    config: std::sync::Arc<dyn ConfigurationPort>,
    selected: Option<PairingId>,
    expected: Option<String>,
    failure: Option<crate::PairingFailure>,
    applied_revision: Option<u64>,
    applied: std::collections::BTreeMap<String, crate::contracts::network::TrustedPeer>,
    local: LocalNetwork,
    /// Set while discovery is wanted but unavailable; see `discover`.
    discovery_error: Option<String>,
    fault: Option<String>,
}
pub(crate) struct Channels {
    pub requests: mpsc::Sender<Request>,
    pub events: mpsc::Sender<NetworkEvent>,
    pub state: watch::Receiver<DeviceState>,
}
pub(crate) fn create(
    network: std::sync::Arc<dyn crate::features::devices::ports::network::NetworkPort>,
    config: std::sync::Arc<dyn ConfigurationPort>,
) -> (Channels, Runtime) {
    let applied = config
        .current()
        .peers
        .into_iter()
        .map(|(id, peer)| (id, peer.trusted))
        .collect();
    let (requests, inbox) = mpsc::channel(32);
    let (events, receiver) = mpsc::channel(32);
    let (state, snapshot) = watch::channel(DeviceState::default());
    (
        Channels {
            requests,
            events,
            state: snapshot,
        },
        Runtime {
            requests: inbox,
            events: receiver,
            state,
            network,
            config,
            selected: None,
            expected: None,
            failure: None,
            applied,
            applied_revision: None,
            local: LocalNetwork::default(),
            discovery_error: None,
            fault: None,
        },
    )
}
impl Runtime {
    pub async fn run(mut self, mut stop: watch::Receiver<bool>) -> Result<()> {
        let mut status = self.network.subscribe();
        let mut config = self.config.subscribe();
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(5));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        if let Err(error) = self.reconcile().await {
            self.fault(&error);
        }
        self.refresh_addresses().await;
        self.publish();
        loop {
            if *stop.borrow() {
                break;
            }
            tokio::select! {
                _ = stop.changed() => break,
                Some(event) = self.events.recv() => {
                    if let Err(error) = self.event(event).await { self.fault(&error); }
                    self.publish();
                },
                request = self.requests.recv() => match request {
                    // `command` publishes its effects before each reply.
                    Some(request) => self.command(request).await,
                    None => break,
                },
                changed = config.changed() => {
                    if changed.is_err() { return Err(Error::Stopped); }
                    if let Err(error) = self.refresh_peer_names().await { self.fault(&error); }
                    if let Err(error) = self.reconcile().await { self.fault(&error); }
                    self.publish();
                },
                changed = status.changed() => {
                    if changed.is_err() { return Err(Error::Stopped); }
                    if let Err(error) = self.refresh_peer_names().await { self.fault(&error); }
                    self.publish();
                },
                _ = tick.tick() => {
                    self.refresh_addresses().await;
                    if let Err(error) = self.refresh_peer_names().await { self.fault(&error); }
                    if let Err(error) = self.reconcile().await { self.fault(&error); }
                    self.publish();
                },
            }
        }
        // Pairing is still alive here; cancel unfinished user interactions before network shutdown.
        for p in self.network.status().pairings {
            if !pairing_ended(p.stage) {
                let _ = self.network.cancel_pairing(p.id).await;
            }
        }
        Ok(())
    }
    /// Published at once: a later successful reconcile in the same step clears the
    /// fault, and that must not hide a failure that already happened.
    fn fault(&mut self, e: &Error) {
        self.fault = Some(e.to_string());
        self.publish();
    }
    fn select_pairing(&mut self, id: PairingId, expected: Option<String>) {
        self.selected = Some(id);
        self.expected = expected;
        self.failure = None;
    }
    fn selected(&self, id: &str) -> Result<PairingId> {
        self.selected
            .as_ref()
            .filter(|selected| selected.as_str() == id)
            .cloned()
            .ok_or(Error::NotFound)
    }
    async fn active(&self) -> Result<bool> {
        match self.selected.clone() {
            Some(id) => self.network.pairing_active(id).await,
            None => Ok(false),
        }
    }
    async fn reconcile(&mut self) -> Result<()> {
        let config = self.config.current();
        if self.applied_revision == Some(config.revision) {
            return Ok(());
        }
        // Revoke removed identities and update discovery without waiting on DNS.
        let mut failure = None;
        for id in self
            .applied
            .keys()
            .filter(|id| !config.peers.contains_key(*id))
            .cloned()
            .collect::<Vec<_>>()
        {
            match self.network.revoke_peer(id.clone()).await {
                Ok(()) => {
                    self.applied.remove(&id);
                }
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
        if let Err(error) = self.discover(config.settings.discoverable, false).await {
            failure.get_or_insert(error);
        }

        // There are at most 64 peers. A missing VPN hostname must not serialize
        // every other lookup behind its timeout. Discard stale work on new settings.
        let mut changes = self.config.subscribe();
        if changes.borrow_and_update().revision != config.revision {
            return Ok(());
        }
        let mut lookups = tokio::task::JoinSet::new();
        for peer in config.peers.into_values() {
            let network = self.network.clone();
            lookups.spawn(async move { pairing::trusted(network.as_ref(), &peer).await });
        }
        while !lookups.is_empty() {
            let result = tokio::select! {biased;
                _ = changes.changed()=>return Ok(()),
                result=lookups.join_next()=>result.expect("nonempty lookup set").map_err(|_|Error::Internal)?,
            };
            match result {
                Ok(trusted) => {
                    let id = trusted.identity.id.clone();
                    if self.applied.get(&id) != Some(&trusted) {
                        match self.network.trust_peer(trusted.clone()).await {
                            Ok(()) => {
                                self.applied.insert(id, trusted);
                            }
                            Err(error) => {
                                failure.get_or_insert(error);
                            }
                        }
                    }
                }
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
        if let Some(error) = failure {
            // Preserve the previous effective revision until all changes apply.
            return Err(error);
        }
        self.applied_revision = Some(config.revision);
        self.fault = None;
        Ok(())
    }
    /// Applies the discoverable setting and, for a search, looks for nearby devices again.
    /// Discovery is optional: devices can still be added by address. While it is wanted
    /// but unavailable, that is onboarding state rather than an error, and a later search
    /// retries starting it. Turning it off must still succeed.
    async fn discover(&mut self, discoverable: bool, search: bool) -> Result<()> {
        let result = async {
            self.network.enable_discovery(discoverable).await?;
            if search {
                self.network.refresh_discovery().await?;
            }
            Ok(())
        }
        .await;
        if !discoverable {
            self.discovery_error = None;
            return result;
        }
        self.discovery_error = result.err().map(|error| error.to_string());
        Ok(())
    }
    async fn refresh_peer_names(&mut self) -> Result<()> {
        let config = self.config.current();
        // Connection names come from the authenticated protocol. Discovery names
        // are only hints and must never replace a saved device's name.
        let names =
            self.network
                .status()
                .connections
                .into_iter()
                .filter(|connection| connection.connected)
                .filter(|connection| {
                    config.peers.get(&connection.peer).is_some_and(|peer| {
                        peer.trusted.identity.device_name != connection.device_name
                    })
                })
                .map(|connection| (connection.peer, connection.device_name))
                .collect::<Vec<_>>();
        if names.is_empty() {
            return Ok(());
        }
        self.config.change(Change::PeerNames(names.clone())).await?;
        // Metadata already came from network; do not reapply trust just to echo
        // the name back into the connection runtime.
        for (id, name) in names {
            if let Some(peer) = self.applied.get_mut(&id) {
                peer.identity.device_name = name;
            }
        }
        Ok(())
    }
    async fn refresh_addresses(&mut self) {
        let status = self.network.status();
        let result = self.network.local_addresses().await;
        self.local.sync_port = status.listen_address.port();
        self.local.pairing_port = status.pairing_address.port();
        match result {
            Ok(addresses) => {
                self.local.addresses = addresses;
                self.local.error = None;
            }
            Err(e) => self.local.error = Some(e.to_string()),
        }
    }
    /// The only projection of this runtime's state to observers.
    fn publish(&self) {
        let net = self.network.status();
        let session =
            self.selected
                .as_ref()
                .and_then(|id| net.pairings.iter().find(|p| &p.id == id))
                .map(|p| PairingSession {
                    id: p.id.as_str().into(),
                    incoming: p.incoming,
                    device_name: p
                        .peer
                        .as_ref()
                        .map_or_else(String::new, |p| p.device_name.clone()),
                    noob_id: p.peer.as_ref().map(|p| p.id.clone()),
                    stage: p.stage,
                    code: p.code.clone(),
                    expires_at_ms: p.expires_at_ms,
                    attempts_left: p.attempts_left,
                    error: self
                        .failure
                        .clone()
                        .or_else(|| p.error.map(pairing::failure))
                        .or_else(|| {
                            (p.stage == PairingStage::EnteringCode && p.attempts_left < 3)
                                .then_some(crate::PairingFailure::IncorrectCode {
                                    remaining: p.attempts_left,
                                })
                        }),
                });
        self.state.publish(DeviceState {
            onboarding: OnboardingSnapshot {
                nearby: net.nearby,
                pairing_address: net.pairing_address.to_string(),
                discovery_error: self.discovery_error.clone(),
                session,
            },
            local: self.local.clone(),
            fault: self.fault.clone(),
            effective_revision: self.applied_revision.unwrap_or_default(),
        });
    }
    async fn event(&mut self, event: NetworkEvent) -> Result<()> {
        match event {
            NetworkEvent::PairingOffered { id, .. } => {
                if self.active().await? {
                    self.network.cancel_pairing(id).await?;
                } else {
                    self.select_pairing(id, None);
                }
            }
            NetworkEvent::PairingVerified { id, peer } => {
                if self.selected.as_ref() != Some(&id) || !self.active().await? {
                    let _ = self.network.complete_pairing(id, false).await;
                    return Ok(());
                }
                let result = pairing::verified(
                    self.network.as_ref(),
                    self.config.as_ref(),
                    id,
                    peer,
                    self.expected.as_deref(),
                )
                .await;
                if let Err(e) = &result {
                    self.failure = Some(match e {
                        Error::Storage(_) => crate::PairingFailure::Storage,
                        Error::AlreadyPaired => crate::PairingFailure::IdentityChanged,
                        _ => crate::PairingFailure::Network(crate::PairingError::Disconnected),
                    });
                }
                result?;
            }
            _ => return Err(Error::Internal),
        }
        Ok(())
    }
    /// A command's effects are published before its reply, so callers observe them on return.
    fn reply<T>(&mut self, reply: Reply<T>, result: Result<T>) {
        self.publish();
        let _ = reply.send(result);
    }
    async fn command(&mut self, request: Request) {
        match request {
            Request::Refresh { reply } => {
                let discoverable = self.config.current().settings.discoverable;
                let result = self.discover(discoverable, true).await;
                self.refresh_addresses().await;
                self.reply(reply, result);
            }
            Request::Begin {
                address,
                expected,
                reply,
            } => {
                let result = async {
                    if self.active().await? {
                        return Err(Error::Busy);
                    }
                    if expected.as_ref().is_some_and(|id| {
                        id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit())
                    }) {
                        return Err(Error::Configuration);
                    }
                    let candidates = expected.as_deref().and_then(|peer| {
                        pairing::discovered_addresses(&self.network.status().nearby, peer, &address)
                    });
                    let addresses = match candidates {
                        Some(addresses) => addresses,
                        None => self.network.resolve(&address).await?,
                    };
                    let id = self.network.start_pairing(addresses).await?;
                    self.select_pairing(id, expected);
                    Ok(())
                }
                .await;
                self.reply(reply, result);
            }
            Request::Accept { id, reply } => {
                let result = async {
                    self.network.accept_pairing(self.selected(&id)?).await?;
                    Ok(())
                }
                .await;
                self.reply(reply, result);
            }
            Request::Code { id, code, reply } => {
                let result = async {
                    self.network
                        .submit_pairing_code(self.selected(&id)?, code)
                        .await?;
                    Ok(())
                }
                .await;
                self.reply(reply, result);
            }
            Request::Dismiss { id, reply } => {
                let result = async {
                    let id = self.selected(&id)?;
                    if self.active().await? {
                        self.network.cancel_pairing(id).await?;
                    }
                    self.selected = None;
                    self.failure = None;
                    Ok(())
                }
                .await;
                self.reply(reply, result);
            }
            Request::Unpair { id, reply } => {
                let result = async {
                    self.config.change(Change::RemovePeer(id.clone())).await?;
                    self.network.revoke_peer(id.clone()).await?;
                    self.applied.remove(&id);
                    Ok(())
                }
                .await;
                self.reply(reply, result);
            }
            Request::Configure {
                id,
                settings,
                reply,
            } => {
                let result = async {
                    settings.validate()?;
                    if let Some(address) = &settings.address
                        && self
                            .config
                            .current()
                            .peers
                            .get(&id)
                            .is_none_or(|peer| peer.settings.address != settings.address)
                    {
                        self.network.resolve(address).await?;
                    }
                    self.config
                        .change(Change::ConfigurePeer(id, settings))
                        .await?;
                    // Persistence is the command result. The configuration watch
                    // drives reconciliation and reports failures independently.
                    Ok(())
                }
                .await;
                self.reply(reply, result);
            }
            #[cfg(any(test, feature = "diagnostics"))]
            Request::Trust { fixture, reply } => {
                let result = async {
                    let addresses = match &fixture.address {
                        Some(v) => self.network.resolve(v).await?,
                        None => vec![],
                    };
                    let peer = crate::contracts::network::TrustedPeer {
                        identity: crate::contracts::network::PublicIdentity {
                            id: fixture.noob_id.clone(),
                            fingerprint: fixture.confirmed_fingerprint,
                            certificate: fixture.certificate,
                            device_name: fixture.device_name,
                        },
                        addresses,
                    };
                    self.config.change(Change::SavePeer(peer.clone())).await?;
                    self.network.trust_peer(peer.clone()).await?;
                    self.applied.insert(fixture.noob_id.clone(), peer);
                    Ok(fixture.noob_id)
                }
                .await;
                self.reply(reply, result);
            }
        }
    }
}
