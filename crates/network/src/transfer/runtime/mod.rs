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
        windows: Option<BTreeMap<String, ReceiveWindow>>,
        reply: oneshot::Sender<Result<TransferId>>,
    },
    CancelOutgoing {
        peer: Option<String>,
        id: TransferId,
        reply: oneshot::Sender<Result<()>>,
    },
    CancelIncoming {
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
        reply: oneshot::Sender<Result<IncomingId>>,
    },
}
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub rows: Vec<TransferStatus>,
    pub ready: BTreeMap<String, ReceiveWindow>,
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
    send_lane: Option<Arc<Semaphore>>,
    generation: u64,
    outbox: Outbox,
    local_epoch: u64,
    remote_epoch: Option<u64>,
    accepting: bool,
    texts: HashMap<String, u64>,
    offers: HashSet<TransferId>,
}
impl Route {
    fn window(&self) -> Option<ReceiveWindow> {
        self.accepting_epoch().map(|epoch| ReceiveWindow {
            generation: self.generation,
            epoch,
        })
    }
    fn accepting_epoch(&self) -> Option<u64> {
        self.remote_epoch
            .filter(|_| self.accepting && !self.outbox.is_closed())
    }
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
            error: error.as_ref().map(transfer_error),
            done,
            total,
            paths: vec![],
            finish_sent: false,
        }
    }
}
pub(super) enum WorkerEvent {
    Packing {
        id: TransferId,
        progress: PackingProgress,
    },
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
                row.interrupt();
                row.status.error = Some(ErrorKind::Stopped);
            }
        }
        self.retire_finished();
        self.publish();
        result
    }
}

// Workers use the outbox for transport. Raw I/O failures here are from
// staging, reading or publishing files, not connection failures.
fn transfer_error(error: &Failure) -> ErrorKind {
    match error {
        Failure::Io(_) => ErrorKind::FileIo,
        _ => error.kind(),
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
        ErrorKind::Directory => WireError::Directory,
        ErrorKind::FileIo => WireError::Io,
        ErrorKind::Unavailable | ErrorKind::Stopped => WireError::Offline,
        ErrorKind::InvalidInput => WireError::Unsupported,
        ErrorKind::SourceChanged => WireError::SourceChanged,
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
        WireError::Directory => Failure::Directory,
        WireError::Io => Failure::FileIo,
        WireError::Unsupported => Failure::InvalidArgument("unsupported transfer"),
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
        let (_tx, rx) = mpsc::channel(1);
        let (inbox, _) = mpsc::channel(1);
        let (_, stop) = watch::channel(false);
        Runtime::new(&Options::default(), rx, inbox, stop)
            .unwrap()
            .0
    }

    #[tokio::test]
    async fn guarded_text_cannot_enter_a_reopened_route() {
        let mut runtime = runtime();
        let peer = "b".repeat(64);
        let outbox = Outbox::new();
        runtime
            .link(LinkEvent::Connected {
                peer: peer.clone(),
                generation: 1,
                outbox: outbox.clone(),
            })
            .unwrap();
        let _ = outbox.next().await;
        runtime
            .message(
                peer.clone(),
                Message::State {
                    epoch: 1,
                    accepting: true,
                },
            )
            .unwrap();
        let window = runtime.routes[&peer].window().unwrap();
        runtime
            .message(
                peer.clone(),
                Message::State {
                    epoch: 2,
                    accepting: false,
                },
            )
            .unwrap();
        runtime
            .message(
                peer.clone(),
                Message::State {
                    epoch: 3,
                    accepting: true,
                },
            )
            .unwrap();
        let mut jobs = JoinSet::new();
        let id = runtime
            .send(
                SendRequest::text(vec![peer.clone()], "old"),
                Some(BTreeMap::from([(peer.clone(), window)])),
                &mut jobs,
            )
            .unwrap();
        assert_eq!(
            runtime.rows[&Key {
                peer,
                id,
                incoming: false
            }]
                .status
                .stage,
            TransferStage::Failed
        );
        outbox.control(Message::Ping).unwrap();
        assert_eq!(outbox.next().await.unwrap(), Message::Ping);
    }

    fn connect(runtime: &mut Runtime, peer: &str, generation: u64) -> Outbox {
        let outbox = Outbox::new();
        runtime
            .link(LinkEvent::Connected {
                peer: peer.into(),
                generation,
                outbox: outbox.clone(),
            })
            .unwrap();
        runtime
            .message(
                peer.into(),
                Message::State {
                    epoch: 1,
                    accepting: true,
                },
            )
            .unwrap();
        outbox
    }

    #[tokio::test]
    async fn packing_is_shared_but_late_samples_cannot_revive_cancelled_or_queued_rows() {
        let mut runtime = runtime();
        let peers = ["a".repeat(64), "b".repeat(64)];
        let _routes = peers.each_ref().map(|peer| connect(&mut runtime, peer, 1));
        let dir = tempfile::tempdir().unwrap();
        let mut jobs = JoinSet::new();
        let id = runtime
            .send(
                SendRequest {
                    targets: peers.to_vec(),
                    content: OutgoingContent::Selection(vec![FileSource::ZipFolder(
                        dir.path().to_owned(),
                    )]),
                    queue: QueuePolicy::Append,
                },
                None,
                &mut jobs,
            )
            .unwrap();
        let keys = peers.each_ref().map(|peer| Key {
            id: id.clone(),
            peer: peer.clone(),
            incoming: false,
        });
        let sample = |files| WorkerEvent::Packing {
            id: id.clone(),
            progress: PackingProgress { files, bytes: 2048 },
        };
        for key in &keys {
            assert_eq!(
                runtime.rows[key].status.packing,
                Some(PackingProgress::default())
            );
        }
        runtime.update(sample(1));
        for key in &keys {
            assert_eq!(runtime.rows[key].status.packing.unwrap().files, 1);
            assert_eq!(runtime.rows[key].status.completed_bytes, 0);
        }
        runtime.cancel_targets(&id, Some(&peers[0])).unwrap();
        assert!(!runtime.preparing[&id].load(Ordering::Acquire));
        let Completion::Prepared {
            id: ready_id,
            result,
        } = jobs.join_next().await.unwrap().unwrap()
        else {
            panic!("expected preparation")
        };
        runtime.prepared(ready_id, result, &mut jobs);
        runtime.update(sample(2));
        let cancelled = &runtime.rows[&keys[0]].status;
        assert_eq!(cancelled.stage, TransferStage::Cancelled);
        assert_eq!(cancelled.packing, None);
        let ready = &runtime.rows[&keys[1]].status;
        assert_eq!(ready.stage, TransferStage::Queued);
        assert_eq!(ready.packing, None);
        assert!(ready.total_bytes > 0);
    }

    #[tokio::test]
    async fn disconnect_before_started_event_distinguishes_dequeued_and_unsent_text() {
        for revoke in [false, true] {
            let mut runtime = runtime();
            let peer = "b".repeat(64);
            let outbox = connect(&mut runtime, &peer, 1);
            assert!(matches!(outbox.next().await, Some(Message::State { .. })));
            let mut jobs = JoinSet::new();
            let mut send = |value| Key {
                id: runtime
                    .send(
                        SendRequest::text(vec![peer.clone()], value),
                        None,
                        &mut jobs,
                    )
                    .unwrap(),
                peer: peer.clone(),
                incoming: false,
            };
            let first = send("first");
            let second = send("second");
            assert_eq!(outbox.next().await.unwrap().text_id(), Some(&first.id));
            if revoke {
                outbox.revoke();
            }
            outbox.close();
            outbox.close();
            runtime.disconnected(&peer, 1);
            assert_eq!(
                runtime.rows[&first].status.stage,
                TransferStage::Unconfirmed
            );
            assert_eq!(runtime.rows[&second].status.stage, TransferStage::Cancelled);
        }
    }

    #[tokio::test]
    async fn file_workers_serialize_per_connection_until_exit_independently_of_join() {
        async fn submit(
            runtime: &mut Runtime,
            jobs: &mut JoinSet<Completion>,
            targets: &[&str],
            path: &std::path::Path,
        ) -> TransferId {
            let id = runtime
                .send(
                    SendRequest {
                        targets: targets.iter().map(|p| p.to_string()).collect(),
                        content: OutgoingContent::Files(vec![path.into()]),
                        queue: QueuePolicy::Append,
                    },
                    None,
                    jobs,
                )
                .unwrap();
            loop {
                match jobs.join_next().await.unwrap().unwrap() {
                    Completion::Finished(done) => runtime.finished(done),
                    Completion::Prepared {
                        id: prepared,
                        result,
                    } => {
                        assert_eq!(id, prepared);
                        runtime.prepared(prepared, result, jobs);
                        return id;
                    }
                }
            }
        }
        async fn next_offer(outbox: &Outbox) -> TransferId {
            loop {
                match outbox.next().await.unwrap() {
                    Message::State { .. } => continue,
                    Message::Offer { id, .. } => return id,
                    _ => panic!("unexpected message before offer"),
                }
            }
        }
        tokio::time::timeout(Duration::from_secs(5), async {
            let mut runtime = runtime();
            let mut jobs = JoinSet::new();
            let file = tempfile::NamedTempFile::new().unwrap();
            let b = "b".repeat(64);
            let c = "c".repeat(64);
            let original = connect(&mut runtime, &b, 1);
            let other = connect(&mut runtime, &c, 2);
            let first = submit(&mut runtime, &mut jobs, &[&b], file.path()).await;
            assert_eq!(next_offer(&original).await, first);
            let second = submit(&mut runtime, &mut jobs, &[&b, &c], file.path()).await;
            assert_eq!(next_offer(&other).await, second);
            original.control(Message::Ping).unwrap();
            assert_eq!(original.next().await.unwrap(), Message::Ping);
            runtime
                .message(
                    b.clone(),
                    Message::Outcome {
                        id: first.clone(),
                        result: ContentResult::Rejected,
                        error: None,
                    },
                )
                .unwrap();
            assert_eq!(next_offer(&original).await, second);
            assert!(
                runtime.rows[&Key {
                    peer: b.clone(),
                    id: first,
                    incoming: false
                }]
                    .worker
                    .is_some()
            );

            let replacement = connect(&mut runtime, &b, 3);
            let third = submit(&mut runtime, &mut jobs, &[&b], file.path()).await;
            runtime.disconnected(&b, 1);
            assert_eq!(next_offer(&replacement).await, third);
            original.close();
            other.close();
            replacement.close();
            while let Some(done) = jobs.join_next().await {
                let Completion::Finished(done) = done.unwrap() else {
                    panic!("unexpected preparation")
                };
                runtime.finished(done);
            }
        })
        .await
        .expect("file workers failed to advance");
    }
}
