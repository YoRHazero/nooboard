#[path = "apply.rs"]
mod apply;
#[path = "observe.rs"]
mod observe;
#[path = "receive.rs"]
mod receive;
#[path = "send.rs"]
mod send;
use crate::contracts::clipboard::Snapshot;
use crate::contracts::network::{IncomingId, NetworkEvent};
use crate::{
    Error, MessageId, Result,
    configuration::ports::settings::ConfigurationPort,
    features::clipboard::application::state::{Operation, SyncState},
    features::clipboard::ports::clipboard::ClipboardPort,
    features::clipboard::ports::history::HistoryPort,
    message::Reply,
    publish::Publish,
};
use std::collections::VecDeque;
use std::sync::Arc;
use tokio::sync::{mpsc, watch};
use tokio::time::{Duration, Instant, sleep_until};
type PreviewResult = (u64, crate::Result<(Vec<u8>, u32, u32)>);
pub(crate) enum Request {
    Send {
        revision: u64,
        pause_generation: u64,
        targets: Vec<String>,
        reply: Reply<MessageId>,
    },
    Files {
        pause_generation: u64,
        targets: Vec<String>,
        paths: Vec<std::path::PathBuf>,
        reply: Reply<()>,
    },
    Cancel {
        key: String,
        reply: Reply<()>,
    },
    CopyReceived {
        key: String,
        reply: Reply<()>,
    },
    CopyHistory {
        id: i64,
        reply: Reply<()>,
    },
}
pub(crate) struct Channels {
    pub requests: mpsc::Sender<Request>,
    pub events: mpsc::Sender<NetworkEvent>,
    pub state: watch::Receiver<SyncState>,
}
struct SettingsRetry {
    deadline: Instant,
    fault: String,
}
struct AutomaticBaseline {
    window: crate::contracts::network::ReceiveWindow,
    enabled_revision: u64,
    clipboard_revision: u64,
}
pub(crate) struct Runtime {
    requests: mpsc::Receiver<Request>,
    events: mpsc::Receiver<NetworkEvent>,
    state: watch::Sender<SyncState>,
    clipboard: Arc<dyn ClipboardPort>,
    content: Arc<dyn crate::features::clipboard::ports::content::ContentPort>,
    network: std::sync::Arc<dyn crate::features::clipboard::ports::network::NetworkPort>,
    config: std::sync::Arc<dyn ConfigurationPort>,
    history: std::sync::Arc<dyn HistoryPort>,
    previews: tokio::task::JoinSet<PreviewResult>,
    activity_stages: std::collections::BTreeMap<String, crate::contracts::network::TransferStage>,
    receive_generation: u64,
    receive_boundary: Option<IncomingId>,
    retry: Option<SettingsRetry>,
    ready: std::collections::BTreeMap<String, AutomaticBaseline>,
    pending_preview: Option<(u64, crate::contracts::clipboard::ImageData)>,
    view: SyncState,
}
pub(crate) fn create(
    clipboard: Arc<dyn ClipboardPort>,
    content: Arc<dyn crate::features::clipboard::ports::content::ContentPort>,
    network: std::sync::Arc<dyn crate::features::clipboard::ports::network::NetworkPort>,
    config: std::sync::Arc<dyn ConfigurationPort>,
    history: std::sync::Arc<dyn HistoryPort>,
    initial: Snapshot,
) -> (Channels, Runtime) {
    let (requests, inbox) = mpsc::channel(32);
    let (events, receiver) = mpsc::channel(16);
    let pending_preview = preview_input(&initial);
    let receive_generation = config.current().receive_generation;
    let view = SyncState {
        current: crate::CurrentClipboard::from_native(initial, None),
        operations: VecDeque::new(),
        activities: VecDeque::new(),
        fault: None,
        application_failures: Default::default(),
        effective_revision: 0,
    };
    let (state, snapshot) = watch::channel(view.clone());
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
            clipboard,
            content,
            network,
            config,
            history,
            receive_generation,
            receive_boundary: None,
            retry: None,
            activity_stages: Default::default(),
            ready: Default::default(),
            previews: Default::default(),
            pending_preview,
            view,
        },
    )
}
fn activity_summary(text: &str) -> String {
    text.chars().take(160).collect()
}
fn preview_input(snapshot: &Snapshot) -> Option<(u64, crate::contracts::clipboard::ImageData)> {
    use crate::contracts::clipboard::{Payload, ReadState};
    match &snapshot.content {
        ReadState::Ready(Payload::Image(image)) => Some((snapshot.revision, image.clone())),
        _ => None,
    }
}
impl Runtime {
    fn set_current(&mut self, snapshot: Snapshot, source: Option<String>) {
        let preview = preview_input(&snapshot);
        self.view.current = crate::CurrentClipboard::from_native(snapshot, source);
        if let Some(preview) = preview {
            self.pending_preview = Some(preview);
            self.start_preview();
        }
    }

    pub async fn run(mut self, mut stop: watch::Receiver<bool>) -> Result<()> {
        let mut changes = self.clipboard.subscribe();
        let mut health = self.clipboard.subscribe_status();
        let mut config = self.config.subscribe();
        let mut network = self.network.subscribe();
        self.start_preview();
        self.apply_settings().await;
        // Subscription may already contain a copy made between baseline read and startup.
        let initial = changes.borrow_and_update().clone();
        if let Some(initial) = initial
            && let Err(error) = self.observe(initial, true).await
        {
            self.fault(&error);
        }
        loop {
            if *stop.borrow() {
                break;
            }
            self.prune();
            self.content_activities();
            self.publish();
            let retry = self.retry.as_ref().map(|r| r.deadline);
            tokio::select! {
                _ = async { sleep_until(retry.expect("guarded retry")).await }, if retry.is_some() => {
                    self.apply_settings().await;
                }
                _ = stop.changed() => break,
                // All native writes execute through this actor.
                Some(event) = self.events.recv() => {
                    if let Err(error) = self.receive(event).await { self.fault(&error); }
                },
                request = self.requests.recv() => match request {
                    Some(request) => self.command(request).await,
                    None => break,
                },
                changed = changes.changed() => {
                    if changed.is_err() { return Err(Error::Stopped); }
                    let snapshot = changes.borrow_and_update().clone();
                    if let Some(snapshot) = snapshot && let Err(error) = self.observe(snapshot, true).await { self.fault(&error); }
                },
                changed = network.changed() => {
                    if changed.is_err() { return Err(Error::Stopped); }
                    if let Err(error) = self.refresh_routes().await { self.retry_settings(&error); }
                },
                changed = config.changed() => {
                    if changed.is_err() { return Err(Error::Stopped); }
                    self.apply_settings().await;
                },
                changed = async { health.as_mut().expect("guarded subscription").changed().await }, if health.is_some() => {
                    let status = health.as_ref().unwrap().borrow().clone();
                    if changed.is_err() { health = None; }
                    match status {
                        crate::contracts::clipboard::ServiceStatus::Stopped { .. } => return Err(Error::Stopped),
                        crate::contracts::clipboard::ServiceStatus::Unavailable(error) => self.fault(&error.into()),
                        _ => {},
                    }
                },
                result = self.previews.join_next(), if !self.previews.is_empty() => {
                    if let Some(Ok((revision, Ok((bytes, width, height))))) = result {
                        use base64::Engine;
                        if self.view.current.revision == revision {
                            self.view.current.preview = Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)));
                            self.view.current.image_width = Some(width);
                            self.view.current.image_height = Some(height);
                        }
                    }
                    self.start_preview();
                },
            }
        }
        self.network.set_accepting(false).await?;
        // Finish the current write before reaching this point; reject queued application work.
        self.events.close();
        while let Some(event) = self.events.recv().await {
            self.reject_pending(event).await;
        }
        self.requests.close();
        self.pending_preview = None;
        while self.previews.join_next().await.is_some() {}
        Ok(())
    }
    async fn refresh_routes(
        &mut self,
    ) -> Result<crate::configuration::domain::model::Configuration> {
        let config = self.config.current();
        let targets =
            crate::features::clipboard::domain::policy::targets(&config, &self.network.status());
        let enabled_revision =
            |id: &String| config.automatic_revisions.get(id).copied().unwrap_or(0);
        self.ready.retain(|id, baseline| {
            targets.get(id) == Some(&baseline.window)
                && baseline.enabled_revision == enabled_revision(id)
        });
        let added = targets
            .into_iter()
            .filter(|(id, _)| !self.ready.contains_key(id))
            .collect::<Vec<_>>();
        if !added.is_empty() {
            let baseline = self.clipboard.read().await?.revision;
            for (id, window) in added {
                let enabled_revision = enabled_revision(&id);
                self.ready.insert(
                    id,
                    AutomaticBaseline {
                        window,
                        enabled_revision,
                        clipboard_revision: baseline,
                    },
                );
            }
        }
        Ok(config)
    }
    fn prune(&mut self) {
        let network = self.network.status();
        let mut ended = 0;
        self.view.operations.retain_mut(|op| {
            for row in &network.transfers {
                if row.stage.is_terminal()
                    && op.matches(row)
                    && let Some(state) = op.deliveries.get_mut(&row.peer)
                {
                    *state = Some(crate::features::clipboard::domain::model::delivery(
                        row.stage, row.error,
                    ));
                }
            }
            if network
                .transfers
                .iter()
                .any(|row| op.matches(row) && !row.stage.is_terminal())
            {
                true
            } else {
                ended += 1;
                ended <= 64
            }
        });
        let operations = &self.view.operations;
        self.view.application_failures.retain(|(id, peer)| {
            operations
                .iter()
                .any(|op| &op.id == id && op.incoming_peer.as_ref() == Some(peer))
        });
    }
    fn fault(&mut self, e: &Error) {
        self.view.fault = Some(e.to_string());
    }
    /// The only projection of this runtime's state to observers.
    fn publish(&self) {
        self.state.publish(self.view.clone());
    }
    /// A command's effects are published before its reply, so callers observe them on return.
    fn reply<T>(&mut self, reply: Reply<T>, result: Result<T>) {
        self.publish();
        let _ = reply.send(result);
    }
    fn retry_settings(&mut self, error: &Error) {
        let fault = error.to_string();
        self.view.fault = Some(fault.clone());
        let deadline = self.retry.as_ref().map_or_else(
            || Instant::now() + Duration::from_secs(1),
            |retry| retry.deadline,
        );
        self.retry = Some(SettingsRetry { deadline, fault });
    }
    async fn apply_settings(&mut self) {
        let previous = self.retry.take();
        if let Err(error) = self.reconcile().await {
            self.retry_settings(&error);
        } else if let Some(retry) = previous
            && self.view.fault.as_ref() == Some(&retry.fault)
        {
            self.view.fault = None;
        }
    }
    async fn reconcile(&mut self) -> Result<()> {
        let config = self.config.current();
        self.network.set_paused(config.settings.paused).await?;
        if self.receive_generation != config.receive_generation {
            // Rotate even if watch coalesced a disable/enable cycle. The network
            // assigns IDs before forwarding events through the application queues.
            let boundary = self
                .network
                .set_accepting(config.settings.accepting())
                .await?;
            self.receive_boundary = Some(boundary);
            self.receive_generation = config.receive_generation;
        }
        // A pause and resume can be coalesced by watch while a native operation runs.
        let ids = self
            .view
            .operations
            .iter()
            .filter(|op| {
                op.incoming_peer.is_none()
                    && (op.pause_generation != config.pause_generation
                        || config.settings.paused
                        || (config.settings.mode == crate::Mode::Manual && op.automatic))
            })
            .map(|op| op.id.clone())
            .collect::<Vec<_>>();
        for id in ids {
            let _ = self.network.cancel_transfer(id).await;
        }
        if !config.settings.paused && config.settings.mode == crate::Mode::Automatic {
            // A per-device opt-out only cancels that device's automatic destinations.
            let rows = self.network.status().transfers;
            for row in rows
                .iter()
                .filter(|row| !row.incoming && !row.stage.is_terminal())
            {
                let automatic = self
                    .view
                    .operations
                    .iter()
                    .any(|op| op.matches(row) && op.automatic);
                if automatic
                    && !config
                        .peers
                        .get(&row.peer)
                        .is_some_and(|peer| peer.settings.auto_send)
                {
                    let _ = self
                        .network
                        .cancel_delivery(row.peer.clone(), row.id.clone())
                        .await;
                }
            }
        }
        // The native clipboard can be temporarily unavailable. Network controls
        // and cancellation must already be in force before reading new baselines.
        if self.refresh_routes().await?.revision == config.revision {
            self.view.effective_revision = config.revision;
        }
        Ok(())
    }
    async fn command(&mut self, request: Request) {
        match request {
            Request::Send {
                pause_generation,
                revision,
                targets,
                reply,
            } => {
                let result = self.send_current(revision, pause_generation, targets).await;
                self.reply(reply, result);
            }
            Request::Files {
                pause_generation,
                paths,
                targets,
                reply,
            } => {
                let result = self
                    .send_payload(
                        crate::contracts::clipboard::Payload::Files(paths),
                        targets,
                        false,
                        pause_generation,
                    )
                    .await
                    .map(|_| ());
                self.reply(reply, result);
            }
            Request::Cancel { key, reply } => {
                let result = async {
                    let row = self
                        .network
                        .status()
                        .transfers
                        .into_iter()
                        .find(|row| {
                            crate::features::clipboard::domain::model::transfer_key(row) == key
                        })
                        .ok_or(Error::NotFound)?;
                    if row.incoming {
                        self.network.cancel_incoming(row.peer, row.id).await?;
                    } else {
                        self.network.cancel_delivery(row.peer, row.id).await?;
                    }
                    Ok(())
                }
                .await;
                self.reply(reply, result);
            }
            Request::CopyReceived { key, reply } => {
                let result = async {
                    let row = self
                        .network
                        .status()
                        .transfers
                        .into_iter()
                        .find(|r| {
                            crate::features::clipboard::domain::model::transfer_key(r) == key
                                && !r.saved_paths.is_empty()
                        })
                        .ok_or(Error::NotFound)?;
                    let payload = crate::contracts::clipboard::Payload::Files(row.saved_paths);
                    self.apply(payload, None).await?;
                    Ok(())
                }
                .await;
                self.reply(reply, result);
            }
            Request::CopyHistory { id, reply } => {
                let result = async {
                    let entry = self.history.get(id).await?;
                    self.apply(crate::contracts::clipboard::Payload::Text(entry.text), None)
                        .await?;
                    Ok(())
                }
                .await;
                self.reply(reply, result);
            }
        }
    }
    fn activity(
        &mut self,
        kind: crate::ActivityKind,
        summary: String,
        source: Option<String>,
        id: Option<MessageId>,
        content: Option<(String, String, crate::ContentStage)>,
    ) {
        let config = self.config.current();
        let device_name = source
            .as_ref()
            .and_then(|id| config.peers.get(id))
            .map(|p| p.trusted.identity.device_name.clone());
        let sequence = self
            .view
            .activities
            .front()
            .map_or(1, |last| last.sequence + 1);
        self.view.activities.push_front(crate::ActivityRecord {
            sequence,
            kind,
            summary,
            at_ms: crate::clock::now_ms(),
            source,
            device_name,
            message_id: id,
            content_task: content.as_ref().map(|(key, _, _)| key.clone()),
            content_node: content.as_ref().map(|(_, node, _)| node.clone()),
            content_stage: content.map(|(_, _, stage)| stage),
        });
        self.view.activities.truncate(30);
    }
    fn content_activities(&mut self) {
        let network = self.network.status();
        self.activity_stages.retain(|key, _| {
            network
                .transfers
                .iter()
                .any(|row| crate::features::clipboard::domain::model::transfer_key(row) == *key)
        });
        for row in &network.transfers {
            let operation = self
                .view
                .operations
                .iter()
                .find(|op| op.matches(row) && op.kind.is_some());
            let Some(operation) = operation else {
                continue;
            };
            let key = crate::features::clipboard::domain::model::transfer_key(row);
            let previous = self.activity_stages.insert(key.clone(), row.stage);
            if previous.is_none() || (row.stage.is_terminal() && previous != Some(row.stage)) {
                let summary = operation.names.join(", ");
                self.activity(
                    if row.incoming {
                        crate::ActivityKind::Received
                    } else {
                        crate::ActivityKind::Sent
                    },
                    activity_summary(&summary),
                    Some(row.peer.clone()),
                    Some(row.id.clone()),
                    Some((
                        key,
                        if row.stage.is_terminal() {
                            "finished"
                        } else {
                            "started"
                        }
                        .into(),
                        crate::features::clipboard::domain::model::content_stage(row.stage),
                    )),
                );
            }
        }
    }
    fn start_preview(&mut self) {
        if self.previews.is_empty()
            && let Some((revision, image)) = self.pending_preview.take()
        {
            let content = self.content.clone();
            self.previews
                .spawn_blocking(move || (revision, content.thumbnail(&image)));
        }
    }
}
