mod dispatch;
mod receiving;
mod sending;
mod state;

use super::{
    files::PreparedBatch,
    protocol::{ContentResult, Manifest, Message, TransferError as WireError},
    *,
};
use crate::{
    connections::{queue::Outbox, runtime::Event as LinkEvent},
    error::{ErrorKind, Failure, InternalResult as Result},
    event::NetworkEvent,
    options::Options,
    publish::Publish,
    random::new_session_id,
};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{Semaphore, mpsc, oneshot, watch},
    task::JoinSet,
};

pub(crate) enum Request {
    Send {
        input: SendRequest,
        reply: oneshot::Sender<Result<TransferId>>,
    },
    Cancel {
        id: TransferId,
        reply: oneshot::Sender<Result<()>>,
    },
    CancelIncoming {
        peer: String,
        id: TransferId,
        reply: oneshot::Sender<Result<()>>,
    },
    CancelDelivery {
        peer: String,
        id: TransferId,
        reply: oneshot::Sender<Result<()>>,
    },
    Decide {
        id: IncomingId,
        decision: ReceiveDecision,
        reply: oneshot::Sender<Result<()>>,
    },
    Complete {
        id: IncomingId,
        outcome: ApplicationOutcome,
        reply: oneshot::Sender<Result<()>>,
    },
    Accepting {
        accepting: bool,
        reply: oneshot::Sender<Result<()>>,
    },
}
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub rows: Vec<TransferStatus>,
    pub ready: BTreeMap<String, u64>,
}
pub(crate) struct Handle {
    pub requests: mpsc::Sender<Request>,
    pub status: watch::Receiver<Snapshot>,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key {
    pub peer: String,
    pub id: TransferId,
    pub incoming: bool,
}
struct Route {
    generation: u64,
    outbox: Outbox,
    local_epoch: u64,
    remote_epoch: Option<u64>,
    accepting: bool,
    texts: HashMap<String, u64>,
    offers: HashSet<TransferId>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ApplicationState {
    NotDispatched,
    Dispatched,
    Reported(ApplicationOutcome),
}
struct Row {
    status: TransferStatus,
    generation: u64,
    outbox: Outbox,
    cancel: Arc<AtomicBool>,
    inbox_id: Option<IncomingId>,
    manifest: Option<Manifest>,
    deadline: Instant,
    /// Present until the runtime joins this worker, even if its receiver has closed.
    worker: Option<mpsc::Sender<Message>>,
    application_reply: Option<oneshot::Sender<ApplicationOutcome>>,
    application: ApplicationState,
    text: bool,
    finish_sent: bool,
    late_receipt: Option<(ContentResult, Option<WireError>)>,
    retired_stage: Option<TransferStage>,
}
/// Byte progress is a sample: a worker reports it at most this often within one stage.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
pub(super) struct Context {
    pub key: Key,
    pub generation: u64,
    pub epoch: u64,
    pub outbox: Outbox,
    pub cancel: Arc<AtomicBool>,
    pub timeout: Duration,
    pub updates: mpsc::Sender<WorkerEvent>,
    /// The last progress actually reported by this worker.
    reported: std::sync::Mutex<Option<(TransferStage, tokio::time::Instant)>>,
}
impl Context {
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    pub async fn cancelled(&self) {
        while !self.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }
    pub async fn message(&self, messages: &mut mpsc::Receiver<Message>) -> Result<Message> {
        tokio::select! {
            _ = self.outbox.closed() => Err(Failure::Disconnected),
            result = tokio::time::timeout(self.timeout, messages.recv()) => {
                result.map_err(|_| Failure::Timeout)?.ok_or(Failure::Disconnected)
            },
        }
    }
    /// Report a stage change or the final byte at once; otherwise sample byte progress.
    pub fn progress(&self, stage: TransferStage, done: u64, total: u64) {
        let now = tokio::time::Instant::now();
        let mut reported = self.reported.lock().unwrap();
        if done < total
            && reported.is_some_and(|(last, at)| last == stage && now - at < PROGRESS_INTERVAL)
        {
            return;
        }
        let sent = self.updates.try_send(WorkerEvent::Progress {
            key: self.key.clone(),
            generation: self.generation,
            stage,
            done,
            total,
        });
        if sent.is_ok() {
            *reported = Some((stage, now));
        }
    }
    pub fn finished(
        &self,
        stage: TransferStage,
        error: Option<Failure>,
        done: u64,
        total: u64,
    ) -> Finished {
        Finished {
            key: self.key.clone(),
            generation: self.generation,
            stage,
            error: error.map(|e| e.kind()),
            done,
            total,
            paths: vec![],
            finish_sent: false,
        }
    }
}
pub(super) enum WorkerEvent {
    Progress {
        key: Key,
        generation: u64,
        stage: TransferStage,
        done: u64,
        total: u64,
    },
    Ready {
        key: Key,
        generation: u64,
        content: ReceivedContent,
        reply: oneshot::Sender<ApplicationOutcome>,
    },
}
pub(super) struct Finished {
    pub key: Key,
    pub generation: u64,
    pub stage: TransferStage,
    pub error: Option<ErrorKind>,
    pub done: u64,
    pub total: u64,
    pub paths: Vec<PathBuf>,
    pub finish_sent: bool,
}
enum Completion {
    Prepared {
        id: TransferId,
        result: Result<(ContentKind, Arc<PreparedBatch>)>,
    },
    Finished(Finished),
}
pub(crate) struct Runtime {
    requests: mpsc::Receiver<Request>,
    links: mpsc::Receiver<LinkEvent>,
    status: watch::Sender<Snapshot>,
    inbox: mpsc::Sender<NetworkEvent>,
    stop: watch::Receiver<bool>,
    updates: mpsc::Sender<WorkerEvent>,
    incoming: mpsc::Receiver<WorkerEvent>,
    routes: BTreeMap<String, Route>,
    rows: BTreeMap<Key, Row>,
    retired: VecDeque<Key>,
    preparing: BTreeMap<TransferId, Arc<AtomicBool>>,
    lanes: BTreeMap<String, Arc<Semaphore>>,
    namespace: String,
    sequence: u64,
    incoming_sequence: u64,
    epoch: u64,
    accepting: bool,
    limit: usize,
    timeout: Duration,
}
impl Runtime {
    pub fn new(
        options: &Options,
        links: mpsc::Receiver<LinkEvent>,
        inbox: mpsc::Sender<NetworkEvent>,
        stop: watch::Receiver<bool>,
    ) -> Result<(Self, Handle)> {
        let (tx, requests) = mpsc::channel(options.queue_capacity);
        let (status, rx) = watch::channel(Snapshot::default());
        let (updates, incoming) = mpsc::channel(64);
        Ok((
            Self {
                requests,
                links,
                status,
                inbox,
                stop,
                updates,
                incoming,
                routes: BTreeMap::new(),
                rows: BTreeMap::new(),
                retired: VecDeque::new(),
                preparing: BTreeMap::new(),
                lanes: BTreeMap::new(),
                namespace: new_session_id()?,
                sequence: 0,
                incoming_sequence: 0,
                epoch: 0,
                accepting: true,
                limit: options.max_transfers,
                timeout: options.operation_timeout,
            },
            Handle {
                requests: tx,
                status: rx,
            },
        ))
    }
    pub async fn run(mut self) -> Result<()> {
        let mut jobs = JoinSet::new();
        // Checks transfer deadlines.
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let result = async {
            loop {
                if *self.stop.borrow() {
                    break;
                }
                tokio::select! {
                    _ = self.stop.changed() => break,
                    event = self.links.recv() => match event {
                        Some(event) => self.link(event)?,
                        None => break,
                    },
                    request = self.requests.recv() => match request {
                        Some(request) => self.request(request, &mut jobs)?,
                        None => break,
                    },
                    Some(event) = self.incoming.recv() => self.update(event),
                    result = jobs.join_next(), if !jobs.is_empty() => {
                        match result.ok_or(Failure::Internal)?.map_err(|_| Failure::Internal)? {
                            Completion::Prepared { id, result } => self.prepared(id, result, &mut jobs),
                            Completion::Finished(finished) => self.finished(finished),
                        }
                    },
                    _ = tick.tick() => self.tick(),
                }
                self.retire_finished();
                self.publish();
            }
            Ok(())
        }.await;
        self.requests.close();
        for cancel in self.preparing.values() {
            cancel.store(true, Ordering::Release);
        }
        for row in self.rows.values_mut() {
            row.cancel.store(true, Ordering::Release);
            row.application_reply.take();
        }
        // Await staging/publication workers: aborting spawn_blocking would leave writes running after shutdown.
        while !jobs.is_empty() {
            tokio::select! {
                Some(event) = self.incoming.recv() => {
                    if let WorkerEvent::Ready { reply, .. } = event {
                        let _ = reply.send(ApplicationOutcome::Failed);
                    }
                },
                result = jobs.join_next() => match result {
                    Some(Ok(Completion::Finished(finished))) => self.finished(finished),
                    Some(Ok(Completion::Prepared { id, .. })) => { self.preparing.remove(&id); },
                    _ => {},
                }
            }
            self.retire_finished();
            self.publish();
        }
        for row in self.rows.values_mut() {
            if !row.status.stage.is_terminal() {
                row.status.stage = if matches!(
                    row.status.stage,
                    TransferStage::Preparing
                        | TransferStage::Queued
                        | TransferStage::WaitingForAcceptance
                ) {
                    TransferStage::Cancelled
                } else {
                    TransferStage::Unconfirmed
                };
                row.status.error = Some(ErrorKind::Stopped);
            }
        }
        self.retire_finished();
        self.publish();
        result
    }
}

pub(super) fn receipt(id: &TransferId, stage: TransferStage, error: Option<ErrorKind>) -> Message {
    let result = match stage {
        TransferStage::Applied => ContentResult::Applied,
        TransferStage::Saved => ContentResult::Saved,
        TransferStage::Rejected => ContentResult::Rejected,
        TransferStage::Cancelled => ContentResult::Cancelled,
        _ => ContentResult::Failed,
    };
    let error = error.map(|e| match e {
        ErrorKind::Timeout => WireError::Timeout,
        ErrorKind::Cancelled => WireError::Cancelled,
        ErrorKind::TooLarge => WireError::TooLarge,
        ErrorKind::Integrity => WireError::Integrity,
        ErrorKind::Busy => WireError::Busy,
        ErrorKind::Protocol => WireError::Protocol,
        _ => WireError::Io,
    });
    Message::Outcome {
        id: id.clone(),
        result,
        error,
    }
}
pub(super) fn from_wire_error(error: WireError) -> Failure {
    match error {
        WireError::Timeout => Failure::Timeout,
        WireError::Cancelled => Failure::Cancelled,
        WireError::TooLarge => Failure::TooLarge,
        WireError::SourceChanged => Failure::SourceChanged,
        WireError::Integrity => Failure::Integrity,
        WireError::Busy => Failure::Busy,
        WireError::Protocol => Failure::Protocol,
        WireError::Offline => Failure::Disconnected,
        _ => Failure::Protocol,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn runtime() -> Runtime {
        observed().0
    }
    fn observed() -> (Runtime, watch::Receiver<Snapshot>) {
        let (_tx, rx) = mpsc::channel(1);
        let (inbox, _) = mpsc::channel(1);
        let (_, stop) = watch::channel(false);
        let (runtime, handle) = Runtime::new(&Options::default(), rx, inbox, stop).unwrap();
        (runtime, handle.status)
    }
    fn sending(runtime: &mut Runtime) -> Key {
        runtime
            .link(LinkEvent::Connected {
                peer: "peer".into(),
                generation: 1,
                outbox: Outbox::new(),
            })
            .unwrap();
        let key = Key {
            peer: "peer".into(),
            id: TransferId {
                session: "0123456789abcdef0123456789abcdef".into(),
                sequence: 1,
            },
            incoming: false,
        };
        let row = runtime.new_row(
            &key,
            &runtime.routes["peer"],
            TransferStage::Sending,
            8,
            false,
        );
        runtime.rows.insert(key.clone(), row);
        key
    }
    #[test]
    fn observers_wake_only_when_the_published_state_changes() {
        let (mut runtime, mut status) = observed();
        let key = sending(&mut runtime);
        runtime.publish();
        status.borrow_and_update();
        // Periodic maintenance and unrelated events leave the view unchanged.
        runtime.tick();
        runtime.publish();
        assert!(!status.has_changed().unwrap(), "maintenance woke observers");
        runtime.update(WorkerEvent::Progress {
            key,
            generation: 1,
            stage: TransferStage::Sending,
            done: 4,
            total: 8,
        });
        runtime.publish();
        assert!(status.has_changed().unwrap(), "progress was not published");
        assert_eq!(status.borrow_and_update().rows[0].completed_bytes, 4);
        runtime.publish();
        assert!(
            !status.has_changed().unwrap(),
            "unchanged state republished"
        );
    }
    #[tokio::test(start_paused = true)]
    async fn workers_sample_byte_progress_but_report_stage_changes_and_the_last_byte_at_once() {
        let mut runtime = runtime();
        let key = sending(&mut runtime);
        let context = runtime.context(&key);
        let mut reported = || {
            let mut events = vec![];
            while let Ok(WorkerEvent::Progress { stage, done, .. }) = runtime.incoming.try_recv() {
                events.push((stage, done));
            }
            events
        };
        context.progress(TransferStage::Sending, 1, 8);
        context.progress(TransferStage::Sending, 2, 8);
        assert_eq!(reported(), [(TransferStage::Sending, 1)]);
        tokio::time::advance(PROGRESS_INTERVAL).await;
        context.progress(TransferStage::Sending, 3, 8);
        context.progress(TransferStage::Sending, 8, 8);
        context.progress(TransferStage::AwaitingReceipt, 8, 8);
        assert_eq!(
            reported(),
            [
                (TransferStage::Sending, 3),
                (TransferStage::Sending, 8),
                (TransferStage::AwaitingReceipt, 8),
            ]
        );
    }
    #[test]
    fn a_closed_or_superseded_connection_event_never_stops_the_service() {
        let mut runtime = runtime();
        let stale = Outbox::new();
        stale.close();
        runtime
            .link(LinkEvent::Connected {
                peer: "peer".into(),
                generation: 1,
                outbox: stale,
            })
            .unwrap();
        assert!(runtime.routes.is_empty());
        let current = Outbox::new();
        runtime
            .link(LinkEvent::Connected {
                peer: "peer".into(),
                generation: 3,
                outbox: current.clone(),
            })
            .unwrap();
        let stale = Outbox::new();
        runtime
            .link(LinkEvent::Connected {
                peer: "peer".into(),
                generation: 2,
                outbox: stale.clone(),
            })
            .unwrap();
        assert!(stale.is_closed());
        assert!(!current.is_closed());
        assert_eq!(runtime.routes["peer"].generation, 3);
        runtime
            .link(LinkEvent::Offline {
                peer: "peer".into(),
                generation: 2,
            })
            .unwrap();
        assert!(!current.is_closed());
        assert_eq!(runtime.routes["peer"].generation, 3);
    }
    fn receiving(runtime: &mut Runtime, token: IncomingId) -> Key {
        runtime
            .link(LinkEvent::Connected {
                peer: "peer".into(),
                generation: 1,
                outbox: Outbox::new(),
            })
            .unwrap();
        let key = Key {
            peer: "peer".into(),
            id: TransferId {
                session: "0123456789abcdef0123456789abcdef".into(),
                sequence: 1,
            },
            incoming: true,
        };
        let mut row = runtime.new_row(
            &key,
            &runtime.routes["peer"],
            TransferStage::Receiving,
            8,
            false,
        );
        row.worker = Some(mpsc::channel(1).0);
        row.inbox_id = Some(token);
        runtime.rows.insert(key.clone(), row);
        key
    }
    #[test]
    fn delayed_ready_events_cannot_reopen_finished_work() {
        let mut runtime = runtime();
        let key = receiving(&mut runtime, IncomingId(1));
        let finished = runtime
            .context(&key)
            .finished(TransferStage::Unconfirmed, None, 8, 8);
        runtime.finished(finished);
        let (reply, mut response) = oneshot::channel();
        runtime.update(WorkerEvent::Ready {
            key: key.clone(),
            generation: 1,
            content: ReceivedContent::Image(vec![]),
            reply,
        });
        assert_eq!(runtime.rows[&key].status.stage, TransferStage::Unconfirmed);
        assert_eq!(
            runtime.rows[&key].application,
            ApplicationState::NotDispatched
        );
        assert_eq!(
            response.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        );
    }

    #[test]
    fn saved_files_accept_an_application_report_only_if_ready_was_dispatched() {
        for cancel_before_ready in [true, false] {
            let mut runtime = runtime();
            let (inbox, mut events) = mpsc::channel(1);
            runtime.inbox = inbox;
            let token = IncomingId(1);
            let key = receiving(&mut runtime, token);
            let paths = vec![PathBuf::from("received")];
            let (reply, mut response) = oneshot::channel();
            if cancel_before_ready {
                runtime
                    .cancel_incoming(key.peer.clone(), key.id.clone())
                    .unwrap();
            }
            runtime.update(WorkerEvent::Ready {
                key: key.clone(),
                generation: 1,
                content: ReceivedContent::Files(paths.clone()),
                reply,
            });
            let expected = if cancel_before_ready {
                assert!(matches!(
                    events.try_recv(),
                    Err(mpsc::error::TryRecvError::Empty)
                ));
                assert_eq!(response.try_recv().unwrap(), ApplicationOutcome::Failed);
                TransferStage::Saved
            } else {
                assert!(
                    matches!(events.try_recv(), Ok(NetworkEvent::ContentReady { id, .. }) if id == token)
                );
                runtime
                    .complete(token, ApplicationOutcome::Applied)
                    .unwrap();
                assert_eq!(response.try_recv().unwrap(), ApplicationOutcome::Applied);
                TransferStage::Applied
            };

            // The worker can finish with Saved even if the actor already recorded Applied.
            let mut finished = runtime
                .context(&key)
                .finished(TransferStage::Saved, None, 8, 8);
            finished.paths = paths.clone();
            runtime.finished(finished);
            let status = &runtime.rows[&key].status;
            assert_eq!(status.stage, expected);
            assert_eq!(status.saved_paths, paths);
            assert_eq!(status.error, None);
            assert!(matches!(
                runtime.complete(token, ApplicationOutcome::Applied),
                Err(Failure::InvalidArgument(_))
            ));
        }
    }
    #[test]
    fn retention_uses_completion_order_and_keeps_active_and_working_rows() {
        let mut runtime = runtime();
        runtime
            .link(LinkEvent::Connected {
                peer: "route".into(),
                generation: 1,
                outbox: Outbox::new(),
            })
            .unwrap();
        let key = |peer: &str, sequence| Key {
            peer: peer.into(),
            id: TransferId {
                session: "0123456789abcdef0123456789abcdef".into(),
                sequence,
            },
            incoming: true,
        };
        let insert = |runtime: &mut Runtime, key: Key, stage, working, token| {
            let mut row = runtime.new_row(&key, &runtime.routes["route"], stage, 1, false);
            if working {
                row.worker = Some(mpsc::channel(1).0);
            }
            if stage == TransferStage::Saved {
                row.status.saved_paths.push(PathBuf::from("received"));
                row.application = ApplicationState::Dispatched;
            }
            row.inbox_id = Some(IncomingId(token));
            runtime.rows.insert(key, row);
            runtime.retire_finished();
        };
        let delayed = key("a", 1);
        insert(
            &mut runtime,
            delayed.clone(),
            TransferStage::Receiving,
            false,
            1,
        );
        let active = key("b", 1);
        insert(
            &mut runtime,
            active.clone(),
            TransferStage::Receiving,
            false,
            2,
        );
        let working = key("c", 1);
        insert(&mut runtime, working.clone(), TransferStage::Saved, true, 3);
        // IDs deliberately run backwards: key order differs from result order.
        for n in 1..=64 {
            insert(
                &mut runtime,
                key("z", 65 - n),
                TransferStage::Saved,
                false,
                100 + n,
            );
        }
        runtime.finish_row(&delayed, TransferStage::Applied, None);
        runtime.retire_finished();
        assert!(
            runtime.rows.contains_key(&delayed),
            "newest completion was immediately evicted"
        );
        assert!(
            !runtime.rows.contains_key(&key("z", 64)),
            "oldest completion was retained"
        );
        assert!(matches!(
            runtime.complete(IncomingId(101), ApplicationOutcome::Applied),
            Err(Failure::NotFound)
        ));
        assert!(matches!(
            runtime.complete(IncomingId(1), ApplicationOutcome::Applied),
            Err(Failure::InvalidArgument(_))
        ));
        assert!(runtime.rows.contains_key(&active));
        assert!(runtime.rows[&working].worker.is_some());
        assert_eq!(runtime.rows.len(), 66);

        // A late application report refreshes a retained result before the next eviction.
        let late = key("z", 63);
        runtime
            .complete(IncomingId(102), ApplicationOutcome::Applied)
            .unwrap();
        runtime.retire_finished();
        insert(&mut runtime, key("a", 2), TransferStage::Saved, false, 4);
        assert_eq!(runtime.rows[&late].status.stage, TransferStage::Applied);
        assert!(matches!(
            runtime.complete(IncomingId(102), ApplicationOutcome::Applied),
            Err(Failure::InvalidArgument(_))
        ));
        assert!(matches!(
            runtime.complete(IncomingId(103), ApplicationOutcome::Applied),
            Err(Failure::NotFound)
        ));
        assert!(!runtime.rows.contains_key(&key("z", 62)));
        assert_eq!(runtime.rows.len(), 66);
    }

    #[test]
    fn receipt_after_worker_exit_but_before_join_waits_for_finish_sent() {
        for finish_sent in [false, true] {
            let mut runtime = runtime();
            let key = sending(&mut runtime);
            let row = runtime.rows.get_mut(&key).unwrap();
            row.worker = Some(mpsc::channel(1).0); // worker already dropped its receiver
            runtime
                .message(
                    key.peer.clone(),
                    Message::Outcome {
                        id: key.id.clone(),
                        result: ContentResult::Applied,
                        error: None,
                    },
                )
                .unwrap();
            assert_eq!(runtime.rows[&key].status.stage, TransferStage::Sending);
            let mut finished = runtime.context(&key).finished(
                TransferStage::Unconfirmed,
                Some(Failure::Timeout),
                8,
                8,
            );
            finished.finish_sent = finish_sent;
            runtime.finished(finished);
            let status = &runtime.rows[&key].status;
            let expected = if finish_sent {
                (TransferStage::Applied, None)
            } else {
                (TransferStage::Unconfirmed, Some(ErrorKind::Timeout))
            };
            assert_eq!((status.stage, status.error), expected);
        }
    }

    #[tokio::test]
    async fn repeated_offer_and_cancel_replay_the_result_on_their_respective_routes() {
        let mut runtime = runtime();
        let old = Outbox::new();
        let current = Outbox::new();
        let peer = "peer".to_owned();
        let id = TransferId {
            session: "a".repeat(32),
            sequence: 1,
        };
        let offer = |epoch| Message::Offer {
            id: id.clone(),
            target_epoch: epoch,
            manifest: Manifest {
                kind: ContentKind::Files,
                files: vec![FileEntry {
                    name: "received".into(),
                    bytes: 1,
                    sha256: [0; 32],
                }],
            },
        };
        for (generation, outbox) in [(1, &old), (2, &current)] {
            runtime
                .link(LinkEvent::Connected {
                    peer: peer.clone(),
                    generation,
                    outbox: outbox.clone(),
                })
                .unwrap();
            let Message::State { epoch, .. } = outbox.next().await.unwrap().message else {
                panic!("expected the admission epoch");
            };
            // A closed application inbox records a terminal rejection on the first route.
            runtime.message(peer.clone(), offer(epoch)).unwrap();
            outbox.control(Message::Ping).unwrap();
            assert_eq!(
                outbox.next().await.unwrap().message,
                receipt(&id, TransferStage::Rejected, Some(ErrorKind::Busy))
            );
            assert_eq!(outbox.next().await.unwrap().message, Message::Ping);
        }
        runtime
            .message(peer, Message::Cancel { id: id.clone() })
            .unwrap();
        old.control(Message::Ping).unwrap();
        current.control(Message::Ping).unwrap();
        assert_eq!(
            old.next().await.unwrap().message,
            receipt(&id, TransferStage::Rejected, Some(ErrorKind::Busy))
        );
        assert_eq!(current.next().await.unwrap().message, Message::Ping);
    }
}
