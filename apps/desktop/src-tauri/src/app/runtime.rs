//! Owns the composed desktop features and their background subscriptions.
use super::{
    adapters::core::{self, Backend, FileTarget},
    snapshot::Snapshot,
};
use crate::{
    error::Result,
    features::{
        file_selection::application::FileSelection,
        lifecycle::application::Lifecycle,
        preferences::{
            application::PreferenceService,
            domain::{Language, Patch},
        },
        tray::{application::TrayService, domain::Summary},
        update::application::Updater,
        window::application::WindowService,
    },
    ipc::subscription::Subscriptions,
};
use std::sync::{Arc, Mutex};
use tokio::{sync::watch, task::JoinHandle};
pub struct Runtime {
    pub backend: Arc<Backend>,
    pub window: Arc<WindowService>,
    pub preferences: Arc<PreferenceService>,
    pub tray: Arc<TrayService>,
    pub lifecycle: Arc<Lifecycle>,
    pub subscriptions: Subscriptions,
    pub terminal_io: crate::ipc::terminal_io::TerminalIo,
    pub files: FileSelection,
    pub updater: Option<Arc<Updater>>,
    state: watch::Sender<Snapshot>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
}
impl Runtime {
    pub fn new(
        backend: Arc<Backend>,
        window: Arc<WindowService>,
        preferences: Arc<PreferenceService>,
        tray: Arc<TrayService>,
        lifecycle: Arc<Lifecycle>,
        files: FileSelection,
        updater: Option<Arc<Updater>>,
    ) -> Self {
        let state = watch::channel(Snapshot {
            revision: 0,
            preferences: preferences.snapshot(),
            window: window.snapshot(),
            tray: tray.snapshot(),
            update: updater.as_ref().and_then(|updater| updater.snapshot()),
        })
        .0;
        let instance = Self {
            backend,
            window,
            preferences,
            tray,
            lifecycle,
            files,
            updater,
            subscriptions: Subscriptions::default(),
            terminal_io: Default::default(),
            state,
            tasks: Mutex::new(vec![]),
        };
        instance.project();
        if let Some(updater) = instance.updater.clone() {
            instance.track(tokio::spawn(async move { updater.run().await }));
        }
        if instance.tray.snapshot().available {
            instance.watch_backend();
        }
        instance
    }
    pub fn track(&self, task: JoinHandle<()>) {
        self.tasks.lock().unwrap().push(task);
    }
    pub fn snapshot(&self) -> Snapshot {
        self.state.borrow().clone()
    }
    pub fn publish(&self) {
        publish(
            &self.state,
            &self.preferences,
            &self.window,
            &self.tray,
            self.updater.as_deref(),
        );
    }
    pub fn subscribe(&self) -> watch::Receiver<Snapshot> {
        self.state.subscribe()
    }
    pub async fn install_update(&self) -> Result<()> {
        let updater = self
            .updater
            .clone()
            .ok_or(crate::error::Error::UpdateUnavailable)?;
        // The install owns its lifecycle even if the invoking webview disconnects.
        tokio::spawn(async move { updater.install().await })
            .await
            .map_err(|_| crate::error::Error::UpdateInstall)?
    }
    pub fn update_preferences(&self, patch: Patch, legacy: Option<Language>) -> Result<Snapshot> {
        self.preferences.update(patch, legacy)?;
        self.publish();
        Ok(self.snapshot())
    }
    pub async fn terminal_upload(
        &self,
        workspace: nooboard_core::terminal::TerminalWorkspace,
        run: nooboard_core::terminal::TerminalRunId,
        directory: String,
        folder: bool,
        conflict: nooboard_core::terminal::FileConflictPolicy,
    ) -> Result<()> {
        let target = super::adapters::terminal_files::TerminalFiles {
            workspace,
            run,
            remote: vec![directory],
            conflict,
        };
        self.files.upload(&target, folder).await
    }
    pub async fn terminal_download(
        &self,
        workspace: nooboard_core::terminal::TerminalWorkspace,
        run: nooboard_core::terminal::TerminalRunId,
        paths: Vec<String>,
        conflict: nooboard_core::terminal::FileConflictPolicy,
    ) -> Result<()> {
        let target = super::adapters::terminal_files::TerminalFiles {
            workspace,
            run,
            remote: paths,
            conflict,
        };
        self.files.download(&target).await
    }
    pub async fn send_files(&self, token: &str, targets: Vec<String>) -> Result<()> {
        let app = self.backend.app().await?;
        let target = FileTarget {
            send: Some(app.prepare_file_send(targets)?),
            backend: &self.backend,
            app,
        };
        self.files.send_files(&target, token).await
    }
    pub async fn open_receive_directory(&self) -> Result<()> {
        let directory = self
            .backend
            .app()
            .await?
            .status()
            .settings
            .receive_directory
            .ok_or(crate::error::Error::ReceiveDirectory)?;
        crate::features::file_selection::adapters::open_directory(directory).await
    }
    pub async fn select_receive_directory(&self) -> Result<()> {
        let target = FileTarget {
            send: None,
            backend: &self.backend,
            app: self.backend.app().await?,
        };
        self.files.receive_directory(&target).await
    }
    fn project(&self) {
        let (mut preferences, mut window) = (self.preferences.subscribe(), self.window.subscribe());
        let state = self.state.clone();
        let tray = self.tray.clone();
        let preference_source = self.preferences.clone();
        let window_source = self.window.clone();
        let updater = self.updater.clone();
        let mut updates = updater.as_ref().map(|updater| updater.subscribe());
        self.track(tokio::spawn(async move {
            loop {
                tokio::select! {
                    result=preferences.changed()=>if result.is_err(){break;},
                    result=window.changed()=>if result.is_err(){break;},
                    result=async { match updates.as_mut() {
                        Some(updates) => updates.changed().await,
                        None => std::future::pending().await,
                    }}=>if result.is_err(){break;},
                }
                preferences.borrow_and_update();
                window.borrow_and_update();
                publish(
                    &state,
                    &preference_source,
                    &window_source,
                    &tray,
                    updater.as_deref(),
                );
            }
        }));
    }
    fn watch_backend(&self) {
        let mut backend = self.backend.subscribe();
        let tray = self.tray.clone();
        self.track(tokio::spawn(async move {
            loop {
                let current = backend.borrow_and_update().clone();
                match current {
                    core::State::Starting => tray.update(Summary::Starting),
                    core::State::Failed | core::State::Stopped => tray.update(Summary::Failed),
                    core::State::Ready(connection) => {
                        let mut snapshots = connection.app.subscribe();
                        loop {
                            tray.update(core::tray_summary(&snapshots.borrow_and_update()));
                            tokio::select! {
                                changed = backend.changed() => {
                                    if changed.is_err() { return; }
                                    break;
                                }
                                changed = snapshots.changed() => {
                                    if changed.is_err() {
                                        tray.update(Summary::Failed);
                                        if backend.changed().await.is_err() { return; }
                                        break;
                                    }
                                }
                            }
                        }
                        continue;
                    }
                }
                if backend.changed().await.is_err() {
                    return;
                }
            }
        }));
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.terminal_io.clear();
        for task in self.tasks.get_mut().unwrap() {
            task.abort();
        }
    }
}

fn publish(
    state: &watch::Sender<Snapshot>,
    preferences: &PreferenceService,
    window: &WindowService,
    tray: &TrayService,
    updater: Option<&Updater>,
) {
    // Read the sources while holding the projection write lock. A delayed observer
    // cannot overwrite a newer synchronous reply with an older captured state.
    state.send_modify(|s| {
        s.revision = s.revision.wrapping_add(1);
        s.preferences = preferences.snapshot();
        tray.refresh(&s.preferences.resolved_language);
        s.window = window.snapshot();
        s.tray = tray.snapshot();
        s.update = updater.and_then(Updater::snapshot);
    });
}
