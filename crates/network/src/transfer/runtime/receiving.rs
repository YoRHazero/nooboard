use super::*;

enum Incoming {
    Text(String),
    Offer(Manifest),
}

impl Row {
    fn receipt(&self, stage: TransferStage, error: Option<ErrorKind>) -> Message {
        let id = &self.status.id;
        if self.text {
            if stage == TransferStage::Applied {
                Message::Applied { id: id.clone() }
            } else {
                Message::Rejected { id: id.clone() }
            }
        } else {
            receipt(id, stage, error)
        }
    }

    fn retained_receipt(&self) -> Option<Message> {
        let stage = self.status.stage;
        (stage.is_terminal() && stage != TransferStage::Unconfirmed)
            .then(|| self.receipt(stage, self.status.error))
    }
}

impl Runtime {
    // Application decisions and reports are infrequent. The token expires with its row.
    fn incoming_row(&mut self, id: IncomingId) -> Result<(&Key, &mut Row)> {
        self.rows
            .iter_mut()
            .find(|(_, row)| row.inbox_id == Some(id))
            .ok_or(Failure::NotFound)
    }

    pub(super) fn cancel_incoming(&mut self, peer: String, id: TransferId) -> Result<()> {
        let key = Key {
            peer: peer.clone(),
            id: id.clone(),
            incoming: true,
        };
        let row = self.rows.get(&key).ok_or(Failure::NotFound)?;
        if row.status.stage.is_terminal() || row.application != ApplicationState::NotDispatched {
            return Err(Failure::InvalidArgument("receive cannot be cancelled"));
        }
        self.message(peer, Message::Cancel { id })
    }
    pub(super) fn decide(
        &mut self,
        id: IncomingId,
        decision: ReceiveDecision,
        jobs: &mut JoinSet<Completion>,
    ) -> Result<()> {
        let (key, row) = self.incoming_row(id)?;
        let key = key.clone();
        if row.status.stage != TransferStage::WaitingForAcceptance {
            return Err(Failure::InvalidArgument("receive stage"));
        }
        let manifest = row.manifest.as_ref().ok_or(Failure::Internal)?;
        let directory = match decision {
            ReceiveDecision::Reject => {
                let _ = row
                    .outbox
                    .control(receipt(&key.id, TransferStage::Rejected, None));
                self.finish_row(&key, TransferStage::Rejected, None);
                return Ok(());
            }
            ReceiveDecision::Accept { directory } => match (manifest.kind, directory) {
                (ContentKind::Files, Some(path)) if !path.as_os_str().is_empty() => path,
                (ContentKind::Image, None) => std::env::temp_dir(),
                _ => return Err(Failure::InvalidArgument("receive destination")),
            },
        };
        let manifest = row.manifest.take().unwrap();
        let (tx, rx) = mpsc::channel(8);
        row.worker = Some(tx);
        row.status.stage = TransferStage::Receiving;
        let context = self.context(&key);
        jobs.spawn(async move {
            Completion::Finished(incoming::run(context, directory, manifest, rx).await)
        });
        Ok(())
    }
    pub(super) fn complete(&mut self, id: IncomingId, outcome: ApplicationOutcome) -> Result<()> {
        let (_, row) = self.incoming_row(id)?;
        if row.application != ApplicationState::Dispatched
            || !matches!(
                row.status.stage,
                TransferStage::WaitingForApplication
                    | TransferStage::Unconfirmed
                    | TransferStage::Cancelling
                    | TransferStage::Saved
            )
        {
            return Err(Failure::InvalidArgument("application stage"));
        }
        if outcome == ApplicationOutcome::Saved && row.status.saved_paths.is_empty() {
            return Err(Failure::InvalidArgument("content was not saved"));
        }
        row.application = ApplicationState::Reported(outcome);
        if let Some(reply) = row.application_reply.take()
            && reply.send(outcome).is_ok()
        {
            return Ok(());
        }
        // The worker may have timed out while the application was applying content.
        // Preserve this authoritative late result instead of treating cancellation as rollback.
        let stage =
            TransferStage::after_application(Some(outcome), !row.status.saved_paths.is_empty());
        let _ = row.outbox.control(row.receipt(stage, None));
        row.status.stage = stage;
        row.status.error = None;
        Ok(())
    }
    fn inbound(&mut self, peer: &str, id: TransferId, epoch: u64, content: Incoming) -> Result<()> {
        let key = Key {
            peer: peer.into(),
            id: id.clone(),
            incoming: true,
        };
        let Some(route) = self.routes.get(peer) else {
            return Ok(());
        };
        let text = matches!(content, Incoming::Text(_));
        let reject = |error| {
            let _ = route.outbox.control(if text {
                Message::Rejected { id: id.clone() }
            } else {
                receipt(&id, TransferStage::Rejected, error)
            });
        };
        if !self.accepting || epoch != route.local_epoch {
            reject(None);
            return Ok(());
        }
        if let Some(row) = self.rows.get(&key) {
            if let Some(message) = row.retained_receipt() {
                let _ = route.outbox.control(message);
            }
            return Ok(());
        }
        if self.pending() >= self.limit
            || self
                .rows
                .iter()
                .filter(|(k, r)| k.peer == peer && k.incoming && !r.status.stage.is_terminal())
                .count()
                >= 2
        {
            reject(Some(ErrorKind::Busy));
            return Ok(());
        }
        let (stage, size) = match &content {
            Incoming::Text(value) => (TransferStage::WaitingForApplication, value.len() as u64),
            Incoming::Offer(manifest) => (TransferStage::WaitingForAcceptance, manifest.bytes()),
        };
        let mut row = self.new_row(&key, Some(route), stage, size, text);
        let route = self.routes.get_mut(peer).unwrap();
        if text {
            if route
                .texts
                .get(&id.session)
                .is_some_and(|sequence| *sequence >= id.sequence)
            {
                let _ = route.outbox.control(Message::Rejected { id });
                return Ok(());
            }
            if route.texts.len() >= 8 && !route.texts.contains_key(&id.session) {
                route.outbox.close();
                return Ok(());
            }
            route.texts.insert(id.session.clone(), id.sequence);
        } else {
            if route.offers.contains(&id) {
                let _ = route
                    .outbox
                    .control(receipt(&id, TransferStage::Rejected, None));
                return Ok(());
            }
            if route.offers.len() >= 1024 {
                route.outbox.close();
                return Ok(());
            }
            route.offers.insert(id.clone());
        }
        self.incoming_sequence = self
            .incoming_sequence
            .checked_add(1)
            .ok_or(Failure::Internal)?;
        let token = IncomingId(self.incoming_sequence);
        row.inbox_id = Some(token);
        let event = match content {
            Incoming::Text(value) => NetworkEvent::ContentReady {
                id: token,
                transfer_id: id,
                peer: peer.into(),
                content: ReceivedContent::Text(value),
            },
            Incoming::Offer(manifest) => {
                let event = NetworkEvent::IncomingOffer {
                    id: token,
                    transfer_id: id,
                    peer: peer.into(),
                    kind: manifest.kind,
                    files: manifest.files.clone(),
                };
                row.manifest = Some(manifest);
                event
            }
        };
        if self.inbox.try_send(event).is_err() {
            row.status.stage = TransferStage::Rejected;
            row.status.error = Some(ErrorKind::Busy);
            let _ = row
                .outbox
                .control(row.receipt(TransferStage::Rejected, Some(ErrorKind::Busy)));
        } else if row.text {
            row.application = ApplicationState::Dispatched;
        }
        self.rows.insert(key, row);
        Ok(())
    }
    pub(super) fn message(&mut self, peer: String, message: Message) -> Result<()> {
        match message {
            Message::State { epoch, accepting } => {
                let route = self.routes.get_mut(&peer).unwrap();
                if epoch == 0 || route.remote_epoch.is_some_and(|old| epoch < old) {
                    route.outbox.close();
                } else {
                    route.remote_epoch = Some(epoch);
                    route.accepting = accepting;
                }
            }
            Message::Device { .. } | Message::Paused { .. } => {}
            Message::Text {
                id,
                target_epoch,
                text,
            } => self.inbound(&peer, id, target_epoch, Incoming::Text(text))?,
            Message::Offer {
                id,
                target_epoch,
                manifest,
            } => self.inbound(&peer, id, target_epoch, Incoming::Offer(manifest))?,
            Message::Applied { ref id } | Message::Rejected { ref id } => {
                let id = id.clone();
                let applied = matches!(message, Message::Applied { .. });
                let key = Key {
                    peer,
                    id,
                    incoming: false,
                };
                if let Some(row) = self.rows.get_mut(&key)
                    && row.text
                    && matches!(
                        row.status.stage,
                        TransferStage::Sending
                            | TransferStage::AwaitingReceipt
                            | TransferStage::Cancelling
                            | TransferStage::Unconfirmed
                    )
                {
                    row.status.stage = if applied {
                        TransferStage::Applied
                    } else {
                        TransferStage::Rejected
                    };
                    row.status.error = None;
                }
            }
            Message::Cancel { id } => {
                let key = Key {
                    peer,
                    id,
                    incoming: true,
                };
                if let Some(row) = self.rows.get_mut(&key) {
                    if let Some(response) = row.retained_receipt() {
                        let _ = row.outbox.control(response);
                    } else if row.worker.is_some() {
                        row.cancel.store(true, Ordering::Release);
                        row.status.stage = TransferStage::Cancelling;
                    } else if row.application == ApplicationState::NotDispatched {
                        let _ =
                            row.outbox
                                .control(receipt(&key.id, TransferStage::Cancelled, None));
                        row.status.stage = TransferStage::Cancelled;
                    }
                    // Content already handed to the application cannot be rolled back by cancellation.
                }
            }
            Message::Chunk { ref id, .. }
            | Message::Finish { ref id }
            | Message::Accept { ref id }
            | Message::ChunkAck { ref id, .. }
            | Message::Outcome { ref id, .. } => {
                let key = Key {
                    peer,
                    id: id.clone(),
                    incoming: matches!(message, Message::Chunk { .. } | Message::Finish { .. }),
                };
                if let Some(row) = self.rows.get_mut(&key) {
                    if let Message::Outcome { result, error, .. } = &message {
                        row.record_receipt(*result, *error);
                    }
                    if let Some(worker) = &row.worker
                        && let Err(mpsc::error::TrySendError::Full(_)) = worker.try_send(message)
                    {
                        row.cancel.store(true, Ordering::Release);
                        row.outbox.close();
                    }
                }
            }
            _ => self.routes[&peer].outbox.close(),
        }
        Ok(())
    }
}
