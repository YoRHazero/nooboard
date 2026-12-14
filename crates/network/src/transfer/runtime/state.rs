use super::*;

impl Runtime {
    /// Retain at most 64 finished rows, evicting in completion order.
    pub(super) fn retire_finished(&mut self) {
        // Completion order is independent of peer IDs, namespaces and submission order.
        self.retired.retain(|key| {
            self.rows
                .get(key)
                .is_some_and(|row| row.status.stage.is_terminal() && row.worker.is_none())
        });
        for (key, row) in &mut self.rows {
            if !row.status.stage.is_terminal() || row.worker.is_some() {
                row.retired_stage = None;
                continue;
            }
            if row.retired_stage != Some(row.status.stage) {
                // A late authoritative outcome makes this result recent again.
                self.retired.retain(|old| old != key);
                self.retired.push_back(key.clone());
                row.retired_stage = Some(row.status.stage);
            }
        }
        while self.retired.len() > 64 {
            let Some(key) = self.retired.pop_front() else {
                break;
            };
            self.rows.remove(&key);
        }
    }
    /// The only projection of this runtime's state to observers.
    pub(super) fn publish(&self) {
        self.status.publish(Snapshot {
            rows: self.rows.values().rev().map(|r| r.status.clone()).collect(),
            ready: self
                .routes
                .iter()
                .filter_map(|(id, r)| Some((id.clone(), r.window()?)))
                .collect(),
        });
    }
    pub(super) fn pending(&self) -> usize {
        self.rows
            .values()
            .filter(|r| r.worker.is_some() || !r.status.stage.is_terminal())
            .count()
    }
    pub(super) fn context(&self, key: &Key) -> Context {
        let row = &self.rows[key];
        Context {
            key: key.clone(),
            generation: row.generation,
            outbox: row.outbox.clone(),
            cancel: row.cancel.clone(),
            timeout: self.timeout,
            updates: self.updates.clone(),
            reported: Default::default(),
        }
    }
    pub(super) fn new_row(
        &self,
        key: &Key,
        route: Option<&Route>,
        stage: TransferStage,
        bytes: u64,
        text: bool,
    ) -> Row {
        Row {
            status: TransferStatus {
                id: key.id.clone(),
                peer: key.peer.clone(),
                incoming: key.incoming,
                stage,
                packing: None,
                completed_bytes: 0,
                total_bytes: bytes,
                error: None,
                saved_paths: vec![],
            },
            generation: route.map_or(0, |r| r.generation),
            outbox: route.map_or_else(Outbox::new, |r| r.outbox.clone()),
            cancel: Arc::new(AtomicBool::new(false)),
            inbox_id: None,
            manifest: None,
            deadline: Instant::now() + self.timeout,
            worker: None,
            application_reply: None,
            application: ApplicationState::NotDispatched,
            text,
            finish_sent: false,
            late_receipt: None,
            retired_stage: None,
        }
    }
    pub(super) fn finish_row(&mut self, key: &Key, stage: TransferStage, error: Option<ErrorKind>) {
        if let Some(row) = self.rows.get_mut(key) {
            row.status.stage = stage;
            row.status.packing = None;
            row.status.error = error;
        }
    }
    pub(super) fn disconnected(&mut self, peer: &str, generation: u64) {
        if self
            .routes
            .get(peer)
            .is_some_and(|r| r.generation == generation)
        {
            self.routes.remove(peer);
        }
        for (key, row) in &mut self.rows {
            if key.peer != peer || row.generation != generation || row.status.stage.is_terminal() {
                continue;
            }
            row.cancel.store(true, Ordering::Release);
            if row.worker.is_none() {
                row.interrupt();
                row.status.error = Some(ErrorKind::Unavailable);
            }
        }
    }
    pub(super) fn update(&mut self, event: WorkerEvent) {
        match event {
            WorkerEvent::Packing { id, progress } => {
                // A sample may be queued behind completion or a per-peer cancellation.
                for (key, row) in &mut self.rows {
                    if !key.incoming && key.id == id && row.status.stage == TransferStage::Preparing
                    {
                        row.status.packing = Some(progress);
                    }
                }
            }
            WorkerEvent::Progress {
                key,
                generation,
                stage,
                done,
                total,
            } => {
                if let Some(row) = self.rows.get_mut(&key)
                    && row.generation == generation
                    && !row.status.stage.is_terminal()
                    && row.status.stage != TransferStage::Cancelling
                {
                    row.status.stage = stage;
                    row.status.completed_bytes = done;
                    row.status.total_bytes = total;
                }
            }
            WorkerEvent::Ready {
                key,
                generation,
                content,
                reply,
            } => {
                if let Some(row) = self.rows.get_mut(&key)
                    && row.generation == generation
                    && row.worker.is_some()
                    && !row.status.stage.is_terminal()
                {
                    if let ReceivedContent::Files(paths) = &content {
                        row.status.saved_paths = paths.clone();
                    }
                    if row.cancel.load(Ordering::Acquire) {
                        let _ = reply.send(ApplicationOutcome::Failed);
                        return;
                    }
                    row.status.stage = TransferStage::WaitingForApplication;
                    let event = NetworkEvent::ContentReady {
                        id: row.inbox_id.unwrap(),
                        transfer_id: key.id.clone(),
                        peer: key.peer,
                        content,
                    };
                    if self.inbox.try_send(event).is_ok() {
                        row.application = ApplicationState::Dispatched;
                        row.application_reply = Some(reply);
                    } else {
                        let _ = reply.send(ApplicationOutcome::Rejected);
                    }
                }
            }
        }
    }
    pub(super) fn finished(&mut self, finished: Finished) {
        if let Some(row) = self.rows.get_mut(&finished.key)
            && row.generation == finished.generation
        {
            row.worker = None;
            row.application_reply = None;
            row.status.stage = finished.stage;
            row.status.error = finished.error;
            row.status.completed_bytes = finished.done;
            row.status.total_bytes = finished.total;
            if !finished.paths.is_empty() {
                row.status.saved_paths = finished.paths;
            }
            row.finish_sent = finished.finish_sent;
            if let ApplicationState::Reported(outcome) = row.application {
                row.status.stage = TransferStage::after_application(
                    Some(outcome),
                    !row.status.saved_paths.is_empty(),
                );
                row.status.error = None;
            }
            if let Some((result, error)) = row.late_receipt.take() {
                row.record_receipt(result, error);
            }
        }
    }
    pub(super) fn tick(&mut self) {
        let closed = self
            .routes
            .iter()
            .filter(|(_, r)| r.outbox.is_closed())
            .map(|(id, r)| (id.clone(), r.generation))
            .collect::<Vec<_>>();
        for (peer, generation) in closed {
            self.disconnected(&peer, generation);
        }
        let now = Instant::now();
        for (key, row) in &mut self.rows {
            if row.worker.is_some() || row.status.stage.is_terminal() || row.deadline > now {
                continue;
            }
            if row.status.stage == TransferStage::Preparing {
                continue;
            }
            if row.status.stage == TransferStage::WaitingForAcceptance {
                let _ = row.outbox.control(receipt(
                    &key.id,
                    TransferStage::Rejected,
                    Some(ErrorKind::Timeout),
                ));
                row.status.stage = TransferStage::Rejected;
            } else if row.status.stage == TransferStage::Queued && row.outbox.cancel(&key.id) {
                row.status.stage = TransferStage::Cancelled;
            } else {
                row.status.stage = TransferStage::Unconfirmed;
            }
            row.status.error = Some(ErrorKind::Timeout);
        }
    }
}

impl Row {
    pub(super) fn interrupt(&mut self) {
        self.status.packing = None;
        self.status.stage = if self.text
            && self.status.stage == TransferStage::Queued
            && !self.outbox.cancel(&self.status.id)
        {
            TransferStage::Unconfirmed
        } else {
            self.status.stage.interrupted()
        };
    }

    pub(super) fn record_receipt(&mut self, result: ContentResult, error: Option<WireError>) {
        if self.worker.is_some() {
            // Finished carries the authoritative finish_sent flag, even if the mailbox already closed.
            self.late_receipt = Some((result, error));
        } else if self.finish_sent
            && (self.status.stage == TransferStage::Unconfirmed
                || (self.status.stage == TransferStage::Saved && result == ContentResult::Applied))
        {
            self.status.stage = result.into();
            self.status.error = error.map(|e| from_wire_error(e).kind());
        }
    }
}
