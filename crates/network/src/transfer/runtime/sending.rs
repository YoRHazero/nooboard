use super::*;

impl Runtime {
    pub(super) fn send(
        &mut self,
        input: SendRequest,
        windows: Option<BTreeMap<String, ReceiveWindow>>,
        jobs: &mut JoinSet<Completion>,
    ) -> Result<TransferId> {
        if self.pending() + input.targets.len() > self.limit
            || (!matches!(input.content, OutgoingContent::Text(_)) && self.preparing.len() >= 4)
        {
            return Err(Failure::Busy);
        }
        self.sequence = self.sequence.checked_add(1).ok_or(Failure::Internal)?;
        let id = TransferId {
            session: self.namespace.clone(),
            sequence: self.sequence,
        };
        let text = matches!(input.content, OutgoingContent::Text(_));
        let size = match &input.content {
            OutgoingContent::Text(s) => s.len() as u64,
            OutgoingContent::Image(s) => s.len() as u64,
            _ => 0,
        };
        let packing = matches!(&input.content, OutgoingContent::Selection(sources)
            if sources.iter().any(|s| matches!(s, FileSource::ZipFolder(_))));
        let mut needs_preparation = false;
        for peer in input.targets {
            let key = Key {
                id: id.clone(),
                peer: peer.clone(),
                incoming: false,
            };
            let route = self.routes.get(&peer);
            let mut row = self.new_row(
                &key,
                route,
                if text {
                    TransferStage::Queued
                } else {
                    TransferStage::Preparing
                },
                size,
                text,
            );
            let epoch = route
                .and_then(Route::window)
                .filter(|window| {
                    windows
                        .as_ref()
                        .is_none_or(|expected| expected.get(&peer) == Some(window))
                })
                .map(|window| window.epoch);
            if epoch.is_none() {
                row.status.stage = TransferStage::Failed;
                row.status.error = Some(ErrorKind::Unavailable);
            } else if let (OutgoingContent::Text(value), Some(epoch)) = (&input.content, epoch) {
                match row.outbox.text(
                    Message::Text {
                        id: id.clone(),
                        target_epoch: epoch,
                        text: value.clone(),
                    },
                    input.queue.clone(),
                ) {
                    Ok(Some(old)) => self.finish_row(
                        &Key {
                            peer: peer.clone(),
                            id: old,
                            incoming: false,
                        },
                        TransferStage::Superseded,
                        None,
                    ),
                    Ok(None) => {}
                    Err(error) => {
                        row.status.stage = TransferStage::Failed;
                        row.status.error = Some(error.kind());
                    }
                }
            }
            if row.status.stage == TransferStage::Preparing {
                needs_preparation = true;
                if packing {
                    row.status.packing = Some(PackingProgress::default());
                }
            }
            self.rows.insert(key, row);
        }
        if needs_preparation {
            let cancel = Arc::new(AtomicBool::new(false));
            self.preparing.insert(id.clone(), cancel.clone());
            let prepared_id = id.clone();
            let updates = self.updates.clone();
            let progress_id = id.clone();
            jobs.spawn(async move {
                let result = tokio::task::spawn_blocking(move || {
                    files::check_cancelled(&cancel)?;
                    let (kind, batch) = match input.content {
                        OutgoingContent::Files(paths) => {
                            let sources =
                                paths.into_iter().map(FileSource::File).collect::<Vec<_>>();
                            (
                                ContentKind::Files,
                                PreparedBatch::from_sources(&sources, &cancel)?,
                            )
                        }
                        OutgoingContent::Selection(sources) => {
                            let mut last = Instant::now();
                            let mut report = |progress| {
                                if packing && last.elapsed() >= PROGRESS_INTERVAL {
                                    // Progress must never block the worker or delay cancellation.
                                    last = Instant::now();
                                    let _ = updates.try_send(WorkerEvent::Packing {
                                        id: progress_id.clone(),
                                        progress,
                                    });
                                }
                            };
                            (
                                ContentKind::Files,
                                PreparedBatch::prepare(&sources, &cancel, &mut report)?,
                            )
                        }
                        OutgoingContent::Image(bytes) => (
                            ContentKind::Image,
                            PreparedBatch::from_bytes("image.png", &bytes)?,
                        ),
                        _ => unreachable!(),
                    };
                    files::check_cancelled(&cancel)?;
                    Ok((kind, Arc::new(batch)))
                })
                .await
                .unwrap_or(Err(Failure::Internal));
                Completion::Prepared {
                    id: prepared_id,
                    result,
                }
            });
        }
        Ok(id)
    }
    pub(super) fn prepared(
        &mut self,
        id: TransferId,
        result: Result<(ContentKind, Arc<PreparedBatch>)>,
        jobs: &mut JoinSet<Completion>,
    ) {
        self.preparing.remove(&id);
        let keys = self
            .rows
            .iter()
            .filter(|(k, r)| {
                k.id == id && !k.incoming && r.status.stage == TransferStage::Preparing
            })
            .map(|(k, _)| k.clone())
            .collect::<Vec<_>>();
        for key in keys {
            let route = self
                .routes
                .get_mut(&key.peer)
                .filter(|r| r.generation == self.rows[&key].generation)
                .and_then(|r| r.accepting_epoch().map(|epoch| (r, epoch)));
            match (&result, route) {
                (Ok((kind, batch)), Some((route, epoch))) => {
                    let lane = route
                        .send_lane
                        .get_or_insert_with(|| Arc::new(Semaphore::new(1)))
                        .clone();
                    let (tx, rx) = mpsc::channel(8);
                    let row = self.rows.get_mut(&key).unwrap();
                    row.worker = Some(tx);
                    row.status.packing = None;
                    row.status.total_bytes = batch.bytes();
                    row.status.stage = TransferStage::Queued;
                    let context = self.context(&key);
                    let kind = *kind;
                    let batch = batch.clone();
                    jobs.spawn(async move {
                        Completion::Finished(
                            outgoing::run(context, epoch, kind, batch, lane, rx).await,
                        )
                    });
                }
                (Err(error), _) => {
                    self.finish_row(&key, TransferStage::Failed, Some(transfer_error(error)))
                }
                _ => self.finish_row(&key, TransferStage::Failed, Some(ErrorKind::Unavailable)),
            }
        }
    }
    pub(super) fn cancel_targets(&mut self, id: &TransferId, peer: Option<&str>) -> Result<()> {
        let mut found = false;
        for (key, row) in &mut self.rows {
            if key.id != *id
                || key.incoming
                || row.status.stage.is_terminal()
                || peer.is_some_and(|peer| peer != key.peer)
            {
                continue;
            }
            found = true;
            row.status.packing = None;
            row.cancel.store(true, Ordering::Release);
            if row.text {
                if row.outbox.cancel(id) {
                    row.status.stage = TransferStage::Cancelled;
                } else {
                    row.status.stage = TransferStage::Cancelling;
                    let _ = row.outbox.control(Message::Cancel { id: id.clone() });
                }
            } else if row.worker.is_some() {
                row.status.stage = TransferStage::Cancelling;
            } else {
                row.status.stage = TransferStage::Cancelled;
            }
        }
        // Preparation is shared. Stop it only after every destination has retired.
        if !self
            .rows
            .iter()
            .any(|(key, row)| key.id == *id && !key.incoming && !row.status.stage.is_terminal())
            && let Some(cancel) = self.preparing.get(id)
        {
            cancel.store(true, Ordering::Release);
        }
        if found {
            Ok(())
        } else {
            Err(Failure::NotFound)
        }
    }
}
