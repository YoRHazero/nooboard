use super::{
    Contact, Control, Endpoint, Error as PairError, Event, PairingId, PairingStatus, Stage,
};
use crate::{
    connections,
    error::{ErrorKind, Failure, InternalResult as Result},
    event::NetworkEvent,
    peers::TrustedPeer,
    publish::Publish,
    random::new_session_id,
};
use std::{
    collections::{BTreeMap, VecDeque},
    net::SocketAddr,
};
use tokio::sync::{mpsc, oneshot, watch};

pub(crate) enum Request {
    Active {
        id: PairingId,
        reply: oneshot::Sender<Result<bool>>,
    },
    Start {
        addresses: Vec<SocketAddr>,
        reply: oneshot::Sender<Result<PairingId>>,
    },
    Accept {
        id: PairingId,
        reply: oneshot::Sender<Result<()>>,
    },
    Code {
        id: PairingId,
        code: zeroize::Zeroizing<String>,
        reply: oneshot::Sender<Result<()>>,
    },
    Cancel {
        id: PairingId,
        reply: oneshot::Sender<Result<()>>,
    },
    Saved {
        id: PairingId,
        saved: bool,
        reply: oneshot::Sender<Result<()>>,
    },
}
pub(crate) struct Handle {
    pub requests: mpsc::Sender<Request>,
    pub status: watch::Receiver<Vec<PairingStatus>>,
    pub address: SocketAddr,
}
struct Pending {
    peer: TrustedPeer,
    saved: oneshot::Sender<bool>,
}
struct ActivePairing {
    status: PairingStatus,
    control: Control,
    pending: Option<Pending>,
}
impl ActivePairing {
    fn new(id: PairingId, incoming: bool, stage: Stage, control: Control) -> Self {
        Self {
            status: PairingStatus {
                id,
                peer: None,
                incoming,
                stage,
                code: None,
                attempts_left: 3,
                expires_at_ms: 0,
                error: None,
            },
            control,
            pending: None,
        }
    }
}
pub(crate) struct Runtime {
    endpoint: Endpoint,
    events: mpsc::Receiver<Event>,
    requests: mpsc::Receiver<Request>,
    status: watch::Sender<Vec<PairingStatus>>,
    inbox: mpsc::Sender<NetworkEvent>,
    stop: watch::Receiver<bool>,
    connections: mpsc::Sender<connections::runtime::Request>,
    active: BTreeMap<PairingId, ActivePairing>,
    finished: VecDeque<PairingStatus>,
}
impl Runtime {
    pub async fn bind(
        address: SocketAddr,
        local: Contact,
        capacity: usize,
        inbox: mpsc::Sender<NetworkEvent>,
        stop: watch::Receiver<bool>,
        connections: mpsc::Sender<connections::runtime::Request>,
    ) -> Result<(Self, Handle)> {
        let (tx, events) = mpsc::channel(64);
        let endpoint = Endpoint::bind(address, local, tx).await?;
        let address = endpoint.address;
        let (sender, requests) = mpsc::channel(capacity);
        let (status, rx) = watch::channel(vec![]);
        Ok((
            Self {
                endpoint,
                events,
                requests,
                status,
                inbox,
                stop,
                connections,
                active: BTreeMap::new(),
                finished: VecDeque::new(),
            },
            Handle {
                requests: sender,
                status: rx,
                address,
            },
        ))
    }
    fn publish(&self) {
        // The public order is by ID, independently of completion order.
        let mut rows: Vec<_> = self
            .active
            .values()
            .map(|s| &s.status)
            .chain(&self.finished)
            .cloned()
            .collect();
        rows.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        self.status.publish(rows);
    }
    fn control(
        &self,
        id: &PairingId,
        allowed: impl FnOnce(&PairingStatus) -> bool,
    ) -> Result<&Control> {
        self.active
            .get(id)
            .filter(|s| allowed(&s.status))
            .map(|s| &s.control)
            .ok_or(Failure::InvalidArgument("pairing stage"))
    }
    async fn retire(&mut self, id: &PairingId, error: Option<ErrorKind>) -> Result<()> {
        let ActivePairing {
            mut status,
            control,
            pending,
        } = self.active.remove(id).ok_or(Failure::NotFound)?;
        control.cancel();
        drop(pending);
        // Release the hold after completion or failure, never while the other side
        // is still saving. A failed save can then be reported as unpaired.
        tokio::select! {
            _ = self.stop.changed() => {},
            _ = self.connections.send(connections::runtime::Request::FinishPairing { id: id.clone() }) => {},
        }
        status.code = None;
        status.stage = if error.is_some() {
            Stage::Failed
        } else {
            Stage::Completed
        };
        status.error = error;
        self.finished.push_back(status);
        while self.active.len() + self.finished.len() > 32 {
            self.finished.pop_front();
        }
        Ok(())
    }
    async fn request(&mut self, request: Request) {
        match request {
            Request::Active { id, reply } => {
                let _ = reply.send(Ok(self.active.contains_key(&id)));
                return;
            }
            Request::Start { addresses, reply } => {
                if reply.is_closed() {
                    return;
                }
                let result = (|| {
                    if self.active.len() >= 8 {
                        return Err(Failure::Busy);
                    }
                    if addresses.is_empty()
                        || addresses.len() > 16
                        || addresses.iter().any(|a| {
                            a.port() == 0 || a.ip().is_unspecified() || a.ip().is_multicast()
                        })
                    {
                        return Err(Failure::InvalidArgument("pairing addresses"));
                    }
                    let id = PairingId(new_session_id()?);
                    let control = self
                        .endpoint
                        .connect(id.clone(), addresses)
                        .map_err(convert)?;
                    let session = ActivePairing::new(id.clone(), false, Stage::Requesting, control);
                    self.active.insert(id.clone(), session);
                    Ok(id)
                })();
                // A cancelled start must not leave an unobservable pairing running.
                if let Err(Ok(id)) = reply.send(result) {
                    let _ = self.retire(&id, Some(ErrorKind::Cancelled)).await;
                }
            }
            Request::Accept { id, reply } => {
                if !reply.is_closed() {
                    let result = self
                        .control(&id, |s| s.incoming && s.stage == Stage::AwaitingApproval)
                        .and_then(|c| c.accept().map_err(convert));
                    let _ = reply.send(result);
                }
            }
            Request::Code { id, code, reply } => {
                if !reply.is_closed() {
                    let result = self
                        .control(&id, |s| s.stage == Stage::EnteringCode)
                        .and_then(|c| c.code(code).map_err(convert));
                    let _ = reply.send(result);
                }
            }
            Request::Cancel { id, reply } => {
                if !reply.is_closed() {
                    let _ = reply.send(self.retire(&id, Some(ErrorKind::Cancelled)).await);
                }
            }
            Request::Saved { id, saved, reply } => {
                if reply.is_closed() {
                    return;
                }
                let result = if let Some(pending) =
                    self.active.get_mut(&id).and_then(|s| s.pending.take())
                {
                    if saved {
                        let (tx, rx) = oneshot::channel();
                        let result = tokio::select! {
                            _ = self.stop.changed() => Err(Failure::Closed),
                            result = async {
                                self.connections.send(connections::runtime::Request::Trust {
                                    peer: pending.peer,
                                    pairing: Some(id.clone()),
                                    reply: tx,
                                }).await.map_err(|_| Failure::Closed)?;
                                rx.await.map_err(|_| Failure::Closed)?
                            } => result,
                        };
                        let _ = pending.saved.send(result.is_ok());
                        result
                    } else {
                        let _ = pending.saved.send(false);
                        Ok(())
                    }
                } else {
                    Err(Failure::NotFound)
                };
                let _ = reply.send(result);
            }
        }
        self.publish();
    }
    async fn event(&mut self, event: Event) {
        match event {
            Event::Offered {
                id,
                peer,
                control,
                incoming,
                expires_at_ms,
            } => {
                // Ignore stale events from already-cancelled outgoing sessions.
                if self.finished.iter().any(|s| s.id == id)
                    || (self.active.len() >= 8 && !self.active.contains_key(&id))
                {
                    control.cancel();
                    return;
                }
                let Ok(public) = peer.into_identity() else {
                    control.cancel();
                    return;
                };
                let session = self
                    .active
                    .entry(id.clone())
                    .and_modify(|s| s.control = control.clone())
                    .or_insert_with(|| {
                        ActivePairing::new(id.clone(), incoming, Stage::AwaitingApproval, control)
                    });
                session.status.peer = Some(public.clone());
                session.status.expires_at_ms = expires_at_ms;
                if incoming
                    && self
                        .inbox
                        .try_send(NetworkEvent::PairingOffered {
                            id: id.clone(),
                            peer: public,
                        })
                        .is_err()
                {
                    let _ = self.retire(&id, Some(ErrorKind::Busy)).await;
                }
            }
            Event::Progress {
                id,
                stage,
                code,
                attempts_left,
                expires_at_ms,
            } => {
                if let Some(session) = self.active.get_mut(&id) {
                    session.status.stage = stage;
                    session.status.code = code;
                    session.status.attempts_left = attempts_left;
                    session.status.expires_at_ms = expires_at_ms;
                }
            }
            Event::Verified {
                id,
                peer,
                address,
                saved,
            } => {
                let Some(session) = self.active.get_mut(&id) else {
                    let _ = saved.send(false);
                    return;
                };
                if let Ok(identity) = peer.into_identity() {
                    let peer = TrustedPeer {
                        identity,
                        addresses: vec![address],
                    };
                    if self
                        .inbox
                        .try_send(NetworkEvent::PairingVerified {
                            id: id.clone(),
                            peer: peer.clone(),
                        })
                        .is_ok()
                    {
                        session.pending = Some(Pending { peer, saved });
                    } else {
                        let _ = saved.send(false);
                        let _ = self.retire(&id, Some(ErrorKind::Busy)).await;
                    }
                } else {
                    let _ = saved.send(false);
                    let _ = self.retire(&id, Some(ErrorKind::Protocol)).await;
                }
            }
            Event::Completed { id } => {
                let _ = self.retire(&id, None).await;
            }
            Event::Failed { id, error } => {
                let _ = self.retire(&id, Some(convert(error).kind())).await;
            }
        }
        self.publish();
    }
    pub async fn run(mut self) -> Result<()> {
        loop {
            if *self.stop.borrow() {
                break;
            }
            tokio::select! {
                _ = self.stop.changed() => break,
                event = self.events.recv() => match event { Some(event) => self.event(event).await, None => break },
                request = self.requests.recv() => match request { Some(request) => self.request(request).await, None => break },
            }
        }
        self.requests.close();
        for id in self.active.keys().cloned().collect::<Vec<_>>() {
            let _ = self.retire(&id, Some(ErrorKind::Stopped)).await;
        }
        self.publish();
        self.endpoint.shutdown().await
    }
}
fn convert(error: PairError) -> Failure {
    match error {
        PairError::Timeout => Failure::Timeout,
        PairError::Cancelled => Failure::Cancelled,
        PairError::Busy => Failure::Busy,
        PairError::Code => Failure::InvalidArgument("pairing code"),
        PairError::Connect | PairError::Disconnected => Failure::Disconnected,
        PairError::Storage => Failure::Persistence,
        _ => Failure::Protocol,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_endpoint_preserves_the_scoped_ipv6_address_used_for_dialing_and_storage() {
        let address = SocketAddr::V6(std::net::SocketAddrV6::new(
            "fe80::7".parse().unwrap(),
            24817,
            9,
            3,
        ));
        assert_eq!(
            super::super::endpoint_address(address),
            "[fe80::7%3]:24817".parse().unwrap()
        );
    }

    async fn ask<T>(
        runtime: &mut Runtime,
        make: impl FnOnce(oneshot::Sender<Result<T>>) -> Request,
    ) -> Result<T> {
        let (reply, result) = oneshot::channel();
        runtime.request(make(reply)).await;
        result.await.unwrap()
    }

    fn offer(contact: &Contact, n: u32) -> (Event, watch::Receiver<bool>) {
        let (control, _, cancelled) = super::super::control();
        let event = Event::Offered {
            id: PairingId(format!("{n:032x}")),
            peer: contact.clone(),
            control,
            incoming: true,
            expires_at_ms: 0,
        };
        (event, cancelled)
    }

    #[tokio::test]
    async fn retired_pairings_release_capacity_and_decline_late_save_requests() {
        let contact = Contact {
            device_name: "peer".into(),
            certificate: crate::test_identity::generate().certificate().to_vec(),
            sync_port: 24816,
        };
        let address = "127.0.0.1:0".parse().unwrap();
        let (_stop, stopped) = watch::channel(false);
        let (inbox, mut events) = mpsc::channel(64);
        let (connections, mut holds) = mpsc::channel(64);
        let (mut runtime, handle) =
            Runtime::bind(address, contact.clone(), 1, inbox, stopped, connections)
                .await
                .unwrap();
        for n in 0..8 {
            runtime.event(offer(&contact, n).0).await;
            assert!(matches!(
                events.try_recv(),
                Ok(NetworkEvent::PairingOffered { .. })
            ));
        }
        let (overflow, cancelled) = offer(&contact, 8);
        runtime.event(overflow).await;
        assert!(*cancelled.borrow());
        assert_eq!(handle.status.borrow().len(), 8);

        let first = PairingId(format!("{:032x}", 0));
        runtime
            .event(Event::Failed {
                id: first.clone(),
                error: PairError::Timeout,
            })
            .await;
        assert!(
            matches!(holds.try_recv(), Ok(connections::runtime::Request::FinishPairing {id}) if id == first)
        );
        let (saved, response) = oneshot::channel();
        runtime
            .event(Event::Verified {
                id: first.clone(),
                peer: contact.clone(),
                address,
                saved,
            })
            .await;
        assert!(!response.await.unwrap());
        runtime.event(Event::Completed { id: first.clone() }).await;
        let (late_offer, cancelled) = offer(&contact, 0);
        runtime.event(late_offer).await;
        assert!(*cancelled.borrow());
        assert_eq!(handle.status.borrow()[0].error, Some(ErrorKind::Timeout));
        assert!(events.try_recv().is_err());
        assert!(holds.try_recv().is_err());

        // Seven sessions stay active; repeatedly admit and retire an eighth one.
        for n in 8..=32 {
            runtime.event(offer(&contact, n).0).await;
            runtime
                .event(Event::Completed {
                    id: PairingId(format!("{n:032x}")),
                })
                .await;
        }
        let status = handle.status.borrow();
        assert!(status.windows(2).all(|pair| pair[0].id < pair[1].id));
        assert_eq!(status.len(), 32);
        assert!(status.iter().all(|s| s.id != first));
        assert_eq!(
            status
                .iter()
                .filter(|s| s.stage == Stage::AwaitingApproval)
                .count(),
            7
        );
        runtime.endpoint.shutdown().await.unwrap();
    }
    #[tokio::test]
    async fn completion_order_and_active_state_are_independent_of_random_ids() {
        let contact = Contact {
            device_name: "peer".into(),
            certificate: crate::test_identity::generate().certificate().to_vec(),
            sync_port: 24816,
        };
        let address = "127.0.0.1:0".parse().unwrap();
        let (_stop, stopped) = watch::channel(false);
        let (inbox, _events) = mpsc::channel(64);
        let (connections, _holds) = mpsc::channel(64);
        let (mut runtime, handle) =
            Runtime::bind(address, contact.clone(), 1, inbox, stopped, connections)
                .await
                .unwrap();

        for n in (1..=32).chain([0]) {
            runtime.event(offer(&contact, n).0).await;
            runtime
                .event(Event::Completed {
                    id: PairingId(format!("{n:032x}")),
                })
                .await;
        }
        let fresh = PairingId(format!("{:032x}", 0));
        assert_eq!(handle.status.borrow()[0].id, fresh);
        let oldest = PairingId(format!("{:032x}", 1));
        assert!(!handle.status.borrow().iter().any(|s| s.id == oldest));
        for id in [fresh, oldest] {
            assert!(
                !ask(&mut runtime, |reply| Request::Active { id, reply })
                    .await
                    .unwrap()
            );
        }
        runtime.event(offer(&contact, 33).0).await;
        let id = PairingId(format!("{:032x}", 33));
        let mut status = handle.status;
        status.borrow_and_update();
        assert!(
            ask(&mut runtime, |reply| Request::Active {
                id: id.clone(),
                reply
            })
            .await
            .unwrap()
        );
        assert!(!status.has_changed().unwrap());

        let cancel = |reply| Request::Cancel {
            id: id.clone(),
            reply,
        };
        ask(&mut runtime, cancel).await.unwrap();
        assert!(status.has_changed().unwrap());
        {
            let rows = status.borrow_and_update();
            let cancelled = rows.last().unwrap();
            assert_eq!(cancelled.id, id);
            assert_eq!(cancelled.stage, Stage::Failed);
            assert_eq!(cancelled.error, Some(ErrorKind::Cancelled));
        }
        assert!(matches!(
            ask(&mut runtime, cancel).await,
            Err(Failure::NotFound)
        ));
        assert!(matches!(
            ask(&mut runtime, |reply| Request::Accept { id, reply }).await,
            Err(Failure::InvalidArgument("pairing stage"))
        ));
        assert!(!status.has_changed().unwrap());
        runtime.endpoint.shutdown().await.unwrap();
    }
}
