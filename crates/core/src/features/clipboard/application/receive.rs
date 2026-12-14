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
        let config = self.config.current();
        let id = match &event {
            NetworkEvent::IncomingOffer { id, .. } | NetworkEvent::ContentReady { id, .. } => *id,
            _ => return Err(Error::Internal),
        };
        if self.receive_generation != config.receive_generation
            || self.receive_boundary.is_some_and(|last| id <= last)
        {
            self.reject_pending(event).await;
            return Ok(());
        }
        match event {
            NetworkEvent::IncomingOffer {
                id,
                transfer_id,
                peer,
                kind,
                files,
            } => {
                let directory = config.settings.receive_directory.clone();
                let accept = config.settings.accepting()
                    && config.peers.contains_key(&peer)
                    && (kind == crate::ContentKind::Image || directory.is_some());
                self.view.operations.push_front(Operation {
                    incoming_peer: Some(peer.clone()),
                    id: transfer_id,
                    automatic: false,
                    deliveries: Default::default(),
                    pause_generation: config.pause_generation,
                    bytes: 0,
                    names: files.iter().map(|f| f.name.clone()).collect(),
                    kind: Some(kind),
                    image_revision: None,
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
                let text = match &payload {
                    Payload::Text(text) => Some(text.clone()),
                    _ => None,
                };
                let clear_generation = self.history.clear_generation();
                let result = self.apply(payload, Some(peer.clone())).await;
                if result.is_ok()
                    && let Some(op) = self.view.operations.iter_mut().find(|op| {
                        op.id == transfer_id
                            && op.incoming_peer.as_ref() == Some(&peer)
                            && op.kind == Some(crate::ContentKind::Image)
                    })
                {
                    op.image_revision = Some(self.view.current.revision);
                }
                if result.is_err() && text.is_none() {
                    self.view
                        .application_failures
                        .insert((transfer_id.clone(), peer.clone()));
                }
                let outcome = if result.is_ok() {
                    ApplicationOutcome::Applied
                } else {
                    ApplicationOutcome::Failed
                };
                // Reporting the actual application outcome must not depend on history persistence.
                let receipt = self.network.complete_incoming(id, outcome).await;
                result?;
                if let Some(text) = text {
                    let summary = activity_summary(&text);
                    if config.settings.history
                        && let Err(error) = self.history.record(
                            text,
                            Some(peer.clone()),
                            config.history_generation,
                            clear_generation,
                        )
                    {
                        self.fault(&error);
                    }
                    self.activity(
                        crate::ActivityKind::Received,
                        summary,
                        Some(peer),
                        Some(transfer_id),
                        None,
                    );
                }
                receipt?;
            }
            _ => return Err(Error::Internal),
        }
        Ok(())
    }
}
