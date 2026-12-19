//! The public application boundary. Handles never own a service lifetime.
pub use crate::{
    app::options::Options,
    app::snapshot::model::{
        ActivityKind, ActivityRecord, AppSnapshot, AppState, ClipboardKind, CurrentClipboard,
        Event, Fault, PeerConnectionState, PeerStatus, Status,
    },
    configuration::domain::model::{Mode, PeerSettings, Settings},
    error::{Error, Result},
    features::clipboard::domain::model::{
        ContentStage, ContentTransfer, Delivery, DeliveryState, Transfer, TransferFailure,
    },
    features::devices::domain::model::{
        LocalNetwork, OnboardingSnapshot, PairingError, PairingFailure, PairingSession,
    },
    features::history::domain::model::HistoryEntry,
};
pub use nooboard_network::{
    ContentKind, FileSource, LocalAddress, NearbyDevice, PairingStage, TransferId as MessageId,
};
// Backend selection is a startup concern; business APIs contain no SQL or driver types.
pub use nooboard_storage::{BackendConfig, SqliteOptions};
#[cfg(feature = "diagnostics")]
pub mod diagnostics {
    pub use crate::PeerFixture;
    pub use crate::diagnostic_support::{Session, trust_peer};
}
#[cfg(any(test, feature = "diagnostics"))]
pub use crate::features::devices::domain::model::PeerFixture;
use crate::{
    configuration::application::runtime::{self as configuration, Change},
    features::clipboard::application::runtime as sync,
    features::devices::application::runtime as devices,
    features::history::application::runtime as history,
    message::request,
};
use tokio::{
    sync::{broadcast, mpsc, watch},
    task::JoinHandle,
};
/// Sole lifetime owner. Drop requests cleanup; shutdown waits for all owned services.
pub struct AppService {
    pub(crate) feature_owners: crate::app::shutdown::SharedOwners,
    pub(crate) stop: watch::Sender<bool>,
    pub(crate) task: Option<JoinHandle<Result<()>>>,
}
impl AppService {
    pub async fn start(options: Options) -> Result<(Self, App)> {
        crate::app::startup::start(options).await
    }
    /// Failure retains ownership and dependencies; callers may retry.
    pub async fn shutdown(&mut self) -> Result<()> {
        // The supervisor may already be draining after a backend failure.
        // Do not wait behind its potentially unconfirmed native cleanup forever.
        self.feature_owners
            .try_lock()
            .map_err(|_| Error::Busy)?
            .shutdown()
            .await?;
        self.stop.send_replace(true);
        let result = match self.task.as_mut() {
            Some(task) => task
                .await
                .map_err(|_| Error::Internal)
                .and_then(|result| result),
            None => Ok(()),
        };
        self.task.take();
        result
    }
}
impl Drop for AppService {
    fn drop(&mut self) {
        let owner = self.feature_owners.clone();
        let stop = self.stop.clone();
        let task = self.task.take();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                owner.lock().await.drain().await;
                stop.send_replace(true);
                if let Some(task) = task {
                    let _ = task.await;
                }
            });
        } else {
            stop.send_replace(true);
        }
    }
}
#[derive(Clone)]
pub struct App {
    pub(crate) sites: sites::SitesWorkspace,
    pub(crate) terminal: terminal::TerminalWorkspace,
    pub(crate) configuration: configuration::Handle,
    pub(crate) devices: mpsc::Sender<devices::Request>,
    pub(crate) sync: mpsc::Sender<sync::Request>,
    pub(crate) pairing_address: std::net::SocketAddr,
    pub(crate) clipboard: watch::Receiver<Option<crate::contracts::clipboard::Snapshot>>,
    pub(crate) history: mpsc::Sender<history::Request>,
    pub(crate) snapshots: watch::Receiver<AppSnapshot>,
    pub(crate) events: broadcast::Sender<Event>,
    pub(crate) stopped: watch::Receiver<bool>,
    #[cfg(any(test, feature = "diagnostics"))]
    pub(crate) certificate: Vec<u8>,
}
impl App {
    pub fn sites(&self) -> sites::SitesWorkspace {
        self.sites.clone()
    }
    pub fn terminal(&self) -> terminal::TerminalWorkspace {
        self.terminal.clone()
    }
    async fn configuration_visible(&self) -> Result<()> {
        let revision = self.configuration.state.borrow().revision;
        let mut snapshots = self.snapshots.clone();
        loop {
            if snapshots.borrow_and_update().status.configuration_revision >= revision {
                return Ok(());
            }
            snapshots.changed().await.map_err(|_| Error::Stopped)?;
        }
    }
    pub fn is_running(&self) -> bool {
        !*self.stopped.borrow() && self.snapshots.borrow().status.state == AppState::Running
    }
    pub fn snapshot(&self) -> AppSnapshot {
        self.snapshots.borrow().clone()
    }
    pub fn status(&self) -> Status {
        self.snapshots.borrow().status.clone()
    }
    pub fn subscribe(&self) -> watch::Receiver<AppSnapshot> {
        self.snapshots.clone()
    }
    pub fn subscribe_snapshots(&self) -> watch::Receiver<AppSnapshot> {
        self.subscribe()
    }
    /// Advisory notifications for diagnostics. Recover from lag using the current snapshot.
    pub fn subscribe_events(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }
    #[cfg(any(test, feature = "diagnostics"))]
    pub fn certificate(&self) -> &[u8] {
        &self.certificate
    }
    pub async fn set_settings(&self, settings: Settings) -> Result<()> {
        if settings.pairing_listen_address
            != self.configuration.current().settings.pairing_listen_address
        {
            let address: std::net::SocketAddr = settings
                .pairing_listen_address
                .parse()
                .map_err(|_| Error::Configuration)?;
            if address.port() != 0 && address != self.pairing_address {
                nooboard_network::NetworkService::check_pairing_address(address)
                    .await
                    .map_err(|_| Error::PairingPortUnavailable)?;
            }
        }
        self.configuration
            .change(Change::Settings(settings))
            .await?;
        self.configuration_visible().await
    }
    pub async fn select_targets(&self, targets: Vec<String>) -> Result<()> {
        self.configuration.change(Change::Targets(targets)).await?;
        self.configuration_visible().await
    }
    pub async fn refresh_discovery(&self) -> Result<()> {
        request(&self.devices, &self.stopped, |reply| {
            devices::Request::Refresh { reply }
        })
        .await
    }
    pub async fn begin_pairing(&self, address: String, expected: Option<String>) -> Result<()> {
        request(&self.devices, &self.stopped, |reply| {
            devices::Request::Begin {
                address,
                expected,
                reply,
            }
        })
        .await
    }
    pub async fn accept_pairing(&self, id: String) -> Result<()> {
        request(&self.devices, &self.stopped, |reply| {
            devices::Request::Accept { id, reply }
        })
        .await
    }
    pub async fn submit_pairing_code(&self, id: String, code: String) -> Result<()> {
        request(&self.devices, &self.stopped, |reply| {
            devices::Request::Code { id, code, reply }
        })
        .await
    }
    pub async fn dismiss_pairing(&self, id: String) -> Result<()> {
        request(&self.devices, &self.stopped, |reply| {
            devices::Request::Dismiss { id, reply }
        })
        .await
    }
    pub async fn unpair(&self, id: String) -> Result<()> {
        request(&self.devices, &self.stopped, |reply| {
            devices::Request::Unpair { id, reply }
        })
        .await?;
        self.configuration_visible().await
    }
    pub async fn configure_peer(&self, id: String, settings: PeerSettings) -> Result<()> {
        request(&self.devices, &self.stopped, |reply| {
            devices::Request::Configure {
                id,
                settings,
                reply,
            }
        })
        .await?;
        self.configuration_visible().await
    }
    pub async fn send_current(&self) -> Result<MessageId> {
        self.send_to(self.configuration.current().manual_targets)
            .await
    }
    /// One-shot destinations. Only select_targets changes the saved selection.
    pub async fn send_to(&self, targets: Vec<String>) -> Result<MessageId> {
        let revision = self
            .clipboard
            .borrow()
            .as_ref()
            .ok_or(Error::Ineligible)?
            .revision;
        self.send_revision(revision, targets).await
    }
    /// Send only the preview the caller confirmed, even across service restarts.
    pub async fn send_preview(
        &self,
        session: &str,
        revision: u64,
        targets: Vec<String>,
    ) -> Result<MessageId> {
        if self.snapshots.borrow().session != session {
            return Err(Error::ClipboardChanged);
        }
        self.check_selected_targets(&targets)?;
        self.send_revision(revision, targets).await
    }
    fn check_selected_targets(&self, targets: &[String]) -> Result<()> {
        if self.configuration.state.borrow().manual_targets != targets {
            return Err(Error::TargetsChanged);
        }
        Ok(())
    }
    async fn send_revision(&self, revision: u64, targets: Vec<String>) -> Result<MessageId> {
        let pause_generation = self.send_generation()?;
        request(&self.sync, &self.stopped, |reply| sync::Request::Send {
            pause_generation,
            revision,
            targets,
            reply,
        })
        .await
    }
    pub async fn send_files(&self, paths: Vec<std::path::PathBuf>) -> Result<()> {
        self.send_files_to(paths, self.configuration.current().manual_targets)
            .await
    }
    pub async fn send_files_to(
        &self,
        paths: Vec<std::path::PathBuf>,
        targets: Vec<String>,
    ) -> Result<()> {
        self.bind_file_send(targets)?.send(paths).await
    }
    fn send_generation(&self) -> Result<u64> {
        let config = self.configuration.state.borrow();
        if config.settings.paused {
            Err(Error::Paused)
        } else {
            Ok(config.pause_generation)
        }
    }
    /// Only open a picker for the saved recipients shown to the user.
    pub fn prepare_file_send(&self, targets: Vec<String>) -> Result<PendingFileSend> {
        self.check_selected_targets(&targets)?;
        self.bind_file_send(targets)
    }
    fn bind_file_send(&self, targets: Vec<String>) -> Result<PendingFileSend> {
        Ok(PendingFileSend {
            app: self.clone(),
            targets,
            pause_generation: self.send_generation()?,
        })
    }
    pub async fn cancel_transfer(&self, key: String) -> Result<()> {
        request(&self.sync, &self.stopped, |reply| sync::Request::Cancel {
            key,
            reply,
        })
        .await
    }
    pub async fn copy_received(&self, key: String) -> Result<()> {
        request(&self.sync, &self.stopped, |reply| {
            sync::Request::CopyReceived { key, reply }
        })
        .await
    }
    pub async fn copy_history(&self, id: i64) -> Result<()> {
        request(&self.sync, &self.stopped, |reply| {
            sync::Request::CopyHistory { id, reply }
        })
        .await
    }
    pub async fn history(
        &self,
        contains: String,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<HistoryEntry>> {
        self.history_filtered(contains, None, limit, offset).await
    }
    pub async fn history_filtered(
        &self,
        contains: String,
        local: Option<bool>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<HistoryEntry>> {
        request(&self.history, &self.stopped, |reply| {
            history::Request::Query {
                contains,
                local,
                limit,
                offset,
                reply,
            }
        })
        .await
    }
    pub async fn delete_history(&self, id: i64) -> Result<()> {
        request(&self.history, &self.stopped, |reply| {
            history::Request::Delete { id, reply }
        })
        .await
    }
    pub async fn clear_history(&self) -> Result<()> {
        request(&self.history, &self.stopped, |reply| {
            history::Request::Clear { reply }
        })
        .await
    }
    #[cfg(any(test, feature = "diagnostics"))]
    pub(crate) async fn trust_peer(&self, fixture: PeerFixture) -> Result<String> {
        request(&self.devices, &self.stopped, |reply| {
            devices::Request::Trust { fixture, reply }
        })
        .await
    }
}

pub struct PendingFileSend {
    app: App,
    targets: Vec<String>,
    pause_generation: u64,
}
impl PendingFileSend {
    pub async fn send(&self, paths: Vec<std::path::PathBuf>) -> Result<()> {
        self.send_selection(paths.into_iter().map(FileSource::File).collect())
            .await
    }
    /// Only explicitly selected folders may be read recursively.
    pub async fn send_selection(&self, sources: Vec<FileSource>) -> Result<()> {
        request(&self.app.sync, &self.app.stopped, |reply| {
            sync::Request::Files {
                pause_generation: self.pause_generation,
                sources,
                targets: self.targets.clone(),
                reply,
            }
        })
        .await
    }
}

/// Terminal workspace use cases and the value contracts needed by consumers.
pub mod terminal {
    pub use crate::features::terminal::{
        application::api::TerminalWorkspace,
        domain::{
            config::{
                CommandConfig, CommandTarget, DependencyConfig, TerminalConfig, TerminalTarget,
                TunnelConfig,
            },
            inputs::*,
            views::*,
        },
    };
    pub use nooboard_terminal::StartFileOperationRequest;
    pub use nooboard_terminal::{
        CancellationToken, CommandConfigId, CommandLifetimePolicy, CommandReusePolicy, CommandRun,
        CommandRunId, CommandRunResult, CommandRunState, DependencyGateState, DependencyOwnerRunId,
        DependencyReleaseReason, DependencyRun, DependencyRunId, DeviceId, FileCleanupIssue,
        FileConflictPolicy, FileOperationPath, FileOperationProgress, FileOperationRun,
        FileOperationRunId, FileOperationRunResult, FileOperationRunState, FileOperationSpec,
        FileTransferItem, RemoteDirectoryEntry, RemoteDirectoryListing, RemoteEntryKind,
        RemotePath, RunId, RunTarget, SshAddressSource, SshAuthKind, SshConnectOptions,
        SshConnectionOwnerRunId, SshPublicKey, SshRunTarget, SshTargetConfigId, SshTargetSummary,
        StopMethod, TerminalConfigId, TerminalConfigReference, TerminalError, TerminalErrorKind,
        TerminalEvent, TerminalEventStream, TerminalIoOptions, TerminalIoTarget,
        TerminalOutputChunk, TerminalOutputError, TerminalOutputStream, TerminalOutputSubscription,
        TerminalRun, TerminalRunId, TerminalRunResult, TerminalRunState, TerminalServiceOptions,
        TerminalShutdownError, TerminalSize, TerminalSnapshot, TerminalSnapshotStream,
        TerminalStopOptions, TerminalSubscription, TerminalSubscriptionError, TunnelConfigId,
        TunnelEndpoint, TunnelForwardConfig, TunnelRun, TunnelRunId, TunnelRunResult,
        TunnelRunState,
    };
}

/// Static site configuration, deployment and local hosting.
pub mod sites {
    pub use crate::features::sites::{
        application::api::SitesWorkspace,
        domain::{
            config::{CopyRef, SiteConfig},
            inputs::*,
            views::*,
        },
    };
    pub use nooboard_sites::{
        DeploymentId, DeploymentPhase, DeploymentProgress, OperationId, RoutingMode, RunId,
        RunState, SiteId, SiteInspection, SiteRun, SitesError,
    };
}
