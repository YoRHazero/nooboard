use super::*;
use crate::contracts::clipboard::Payload;
use crate::contracts::network::{ApplicationOutcome, NetworkEvent, ReceiveDecision};
impl Runtime {
    pub(super) async fn reject_pending(&self, event: NetworkEvent) {
        match event {
            NetworkEvent::IncomingOffer { id, .. } => {
                let _ = self
                    .network
                    .decide_incoming(id, ReceiveDecision::Reject)
                    .await;
            }
            NetworkEvent::ContentReady { id, .. } => {
                let _ = self
                    .network
                    .complete_incoming(id, ApplicationOutcome::Rejected)
                    .await;
            }
            _ => {}
        }
    }

    pub(super) async fn receive(&mut self, event: NetworkEvent) -> Result<()> {
        match event {
            NetworkEvent::IncomingOffer {
                id,
                transfer_id,
                peer,
                kind,
                files,
            } => {
                let config = self.config.current();
                let directory = config.settings.receive_directory.clone();
                let accept = config.settings.accepting()
                    && config.peers.contains_key(&peer)
                    && (kind == crate::ContentKind::Image || directory.is_some());
                self.operations.push_front(Operation {
                    incoming_peer: Some(peer.clone()),
                    id: transfer_id,
                    automatic: false,
                    bytes: 0,
                    names: files.iter().map(|f| f.name.clone()).collect(),
                    kind: Some(kind),
                    at_ms: crate::clock::now_ms(),
                });
                self.network
                    .decide_incoming(
                        id,
                        if accept {
                            ReceiveDecision::Accept {
                                directory: if kind == crate::ContentKind::Files {
                                    directory
                                } else {
                                    None
                                },
                            }
                        } else {
                            ReceiveDecision::Reject
                        },
                    )
                    .await?;
            }
            NetworkEvent::ContentReady {
                id,
                transfer_id,
                peer,
                content,
            } => {
                let config = self.config.current();
                if !config.settings.accepting() || !config.peers.contains_key(&peer) {
                    self.network
                        .complete_incoming(id, ApplicationOutcome::Rejected)
                        .await?;
                    return Ok(());
                }
                let payload = match self.content.incoming(content) {
                    Ok(p) => p,
                    Err(e) => {
                        self.network
                            .complete_incoming(id, ApplicationOutcome::Failed)
                            .await?;
                        return Err(e);
                    }
                };
                let result = self.apply(payload.clone(), Some(peer.clone())).await;
                if result.is_err() && !matches!(payload, Payload::Text(_)) {
                    self.application_failures
                        .insert((transfer_id.clone(), peer.clone()));
                }
                let outcome = if result.is_ok() {
                    ApplicationOutcome::Applied
                } else {
                    ApplicationOutcome::Failed
                };
                // Reporting the actual application outcome must not depend on history persistence.
                let receipt = self.network.complete_incoming(id, outcome).await;
                if result.is_ok() {
                    let text = match &payload {
                        Payload::Text(t) => {
                            if let Err(e) =
                                self.history
                                    .record(t.clone(), Some(peer.clone()), &config.settings)
                            {
                                self.fault(&e);
                            }
                            t.clone()
                        }
                        _ => "Received content".into(),
                    };
                    if matches!(payload, Payload::Text(_)) {
                        self.activity(
                            crate::ActivityKind::Received,
                            &text,
                            Some(peer.clone()),
                            Some(transfer_id.clone()),
                            None,
                        );
                    }
                }
                result?;
                receipt?;
            }
            _ => return Err(Error::Internal),
        }
        Ok(())
    }
}
