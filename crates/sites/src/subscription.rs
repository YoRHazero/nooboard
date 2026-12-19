use crate::{DeploymentInfo, DeploymentProgress, OperationId, Result, RunId, SiteRun, SitesError};
use tokio::sync::{broadcast, oneshot, watch};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SitesSnapshot {
    pub runs: Vec<SiteRun>,
    pub operations: Vec<DeploymentProgress>,
    pub closing: bool,
}

/// Best-effort notifications. Use command replies to coordinate mutations.
#[derive(Clone, Debug)]
pub enum SitesEvent {
    RunFinished {
        id: RunId,
        result: Result<()>,
    },
    DeploymentFinished {
        id: OperationId,
        result: Result<DeploymentInfo>,
    },
}

pub struct SitesSubscription {
    pub snapshots: watch::Receiver<SitesSnapshot>,
    pub events: broadcast::Receiver<SitesEvent>,
}

pub(crate) struct Publisher {
    state: watch::Sender<SitesSnapshot>,
    events: broadcast::Sender<SitesEvent>,
}

/// Handles retain the last snapshot without keeping either channel open.
#[derive(Clone)]
pub(crate) struct Observer {
    state: watch::Receiver<SitesSnapshot>,
    events: broadcast::WeakSender<SitesEvent>,
}

impl Publisher {
    pub fn new(capacity: usize) -> Self {
        Self {
            state: watch::Sender::new(SitesSnapshot::default()),
            events: broadcast::Sender::new(capacity),
        }
    }
    pub fn observer(&self) -> Observer {
        Observer {
            events: self.events.downgrade(),
            state: self.state.subscribe(),
        }
    }
    pub fn publish(&self, snapshot: SitesSnapshot) {
        self.state.send_replace(snapshot);
    }
    pub fn notify(&self, event: SitesEvent) {
        let _ = self.events.send(event);
    }
}

impl Observer {
    pub fn snapshot(&self) -> SitesSnapshot {
        self.state.borrow().clone()
    }
    pub fn subscribe(&self) -> SitesSubscription {
        let events = match self.events.upgrade() {
            Some(sender) => sender.subscribe(),
            None => broadcast::channel(1).1,
        };
        let mut snapshots = self.state.clone();
        snapshots.mark_unchanged();
        SitesSubscription { events, snapshots }
    }
}

/// A reliable completion channel for an accepted operation.
/// Dropping it detaches the observer. Use cancel_deployment to request cancellation.
pub struct DeploymentTask {
    pub(crate) id: OperationId,
    pub(crate) reply: oneshot::Receiver<Result<DeploymentInfo>>,
}

impl DeploymentTask {
    pub fn id(&self) -> OperationId {
        self.id
    }
    pub async fn wait(self) -> Result<DeploymentInfo> {
        self.reply.await.map_err(|_| SitesError::WorkerFailed)?
    }
}
