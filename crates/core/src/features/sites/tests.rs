//! Controlled faults at the two external boundaries. File copies, response
//! streaming, run identity and listener ownership use the real Sites service.
use super::{
    application::{Runtime, service::SitesFeatureService},
    domain::config::Catalog,
    ports::{engine::Engine, repository::Repository},
};
use crate::{
    Error, Result,
    contracts::{PortFuture, sites::*},
    sites::{CreateSite, SiteIssueKind, SitePatch, SitesAvailability},
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Notify, watch};

#[derive(Clone, Copy)]
enum Fault {
    Before,
    After,
    Indeterminate,
}

#[derive(Default)]
struct ScriptedRepository {
    document: Mutex<Catalog>,
    fail: Mutex<Option<(u64, Fault)>>,
    unreadable: AtomicBool,
}

impl ScriptedRepository {
    fn fail_next(&self, offset: u64, fault: Fault) {
        *self.fail.lock().unwrap() = Some((self.document.lock().unwrap().revision + offset, fault));
    }
}
impl Repository for ScriptedRepository {
    fn load(&self) -> PortFuture<'_, Catalog> {
        Box::pin(async {
            if self.unreadable.load(Ordering::SeqCst) {
                return Err(Error::Internal);
            }
            Ok(self.document.lock().unwrap().clone())
        })
    }
    fn check_size(&self, _: &Catalog) -> Result<()> {
        Ok(())
    }
    fn save<'a>(&'a self, next: &'a Catalog) -> PortFuture<'a, ()> {
        Box::pin(async move {
            let fault = self
                .fail
                .lock()
                .unwrap()
                .take_if(|(rev, _)| *rev == next.revision);
            if !matches!(fault, Some((_, Fault::Before))) {
                *self.document.lock().unwrap() = next.clone();
            }
            if matches!(fault, Some((_, Fault::Indeterminate))) {
                self.unreadable.store(true, Ordering::SeqCst);
            }
            if fault.is_some() {
                return Err(Error::Internal);
            }
            Ok(())
        })
    }
}

struct Controlled {
    sites: nooboard_sites::Sites,
    fail_activate: AtomicBool,
    pause: AtomicBool,
    entered: Notify,
    resume: Notify,
}
impl Engine for Controlled {
    fn subscribe(&self) -> watch::Receiver<SitesSnapshot> {
        Engine::subscribe(&self.sites)
    }
    fn prepare(
        &self,
        site: SiteId,
        id: DeploymentId,
        path: PathBuf,
    ) -> PortFuture<'_, DeploymentInfo> {
        Box::pin(async move {
            if self.pause.swap(false, Ordering::SeqCst) {
                self.entered.notify_one();
                self.resume.notified().await;
            }
            self.sites.prepare(site, id, path).await
        })
    }
    fn activate(&self, run: RunId, id: DeploymentId) -> PortFuture<'_, SiteRun> {
        if self.fail_activate.swap(false, Ordering::SeqCst) {
            return Box::pin(async { Err(Error::Internal) });
        }
        self.sites.activate(run, id)
    }
    fn inspect(&self, path: PathBuf) -> PortFuture<'_, SiteInspection> {
        Engine::inspect(&self.sites, path)
    }
    fn list(&self) -> PortFuture<'_, Vec<DeploymentId>> {
        self.sites.list()
    }
    fn status(&self, id: DeploymentId) -> PortFuture<'_, DeploymentStatus> {
        self.sites.status(id)
    }
    fn start(&self, req: StartSite) -> PortFuture<'_, SiteRun> {
        self.sites.start(req)
    }
    fn stop(&self, id: RunId) -> PortFuture<'_, ()> {
        self.sites.stop(id)
    }
    fn remove(&self, id: DeploymentId) -> PortFuture<'_, ()> {
        self.sites.remove(id)
    }
    fn cancel(&self, id: OperationId) -> PortFuture<'_, ()> {
        self.sites.cancel(id)
    }
    fn export(&self, id: DeploymentId, path: PathBuf) -> PortFuture<'_, ()> {
        self.sites.export(id, path)
    }
}

struct Fixture {
    service: SitesFeatureService,
    engine: Arc<Controlled>,
    db: Arc<ScriptedRepository>,
    input: CreateSite,
    _files: tempfile::TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let files = tempfile::tempdir().unwrap();
        let source = files.path().join("dist");
        std::fs::create_dir(&source).unwrap();
        std::fs::write(source.join("index.html"), "content").unwrap();
        let owner = nooboard_sites::SitesService::start(nooboard_sites::SitesOptions::new(
            files.path().join("managed"),
        ))
        .await
        .unwrap();
        let engine = Arc::new(Controlled {
            sites: owner.handle(),
            fail_activate: AtomicBool::new(false),
            pause: AtomicBool::new(false),
            entered: Notify::new(),
            resume: Notify::new(),
        });
        let db = Arc::new(ScriptedRepository::default());
        let service = Runtime::launch(db.clone(), engine.clone(), Box::new(owner)).await;
        Self {
            service,
            engine,
            db,
            input: CreateSite {
                name: "book".into(),
                source,
                ..Default::default()
            },
            _files: files,
        }
    }

    async fn settle(&self) {
        let mut views = self.service.workspace.subscribe();
        tokio::time::timeout(Duration::from_secs(5), async {
            while !views.borrow_and_update().reclaim.is_empty() {
                views.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn delayed_copy_keeps_its_reservation_and_rebases_onto_latest_catalog() {
    let mut f = Fixture::new().await;
    let api = f.service.workspace.clone();
    let site = api.create_site(f.input.clone()).await.unwrap().site_id;
    f.engine.pause.store(true, Ordering::SeqCst);
    let writer = api.clone();
    let source = f.input.source.clone();
    let task = tokio::spawn(async move { writer.redeploy(site, source).await });
    tokio::time::timeout(Duration::from_secs(3), f.engine.entered.notified())
        .await
        .unwrap();
    let staged = f.db.load().await.unwrap();
    assert_eq!(staged.reclaim.len(), 1);
    assert_ne!(
        staged.reclaim[0].deployment_id,
        staged.site(site).unwrap().deployment_id
    );
    assert!(matches!(api.delete_site(site).await, Err(Error::Busy)));
    let other = api.create_site(f.input.clone()).await.unwrap().site_id;
    api.retry_pending().await.unwrap();
    assert_eq!(api.snapshot().reclaim, staged.reclaim);
    f.engine.resume.notify_one();
    task.await.unwrap().unwrap();
    f.settle().await;
    let after = f.db.load().await.unwrap();
    assert_eq!(
        after.site(site).unwrap().deployment_id,
        staged.reclaim[0].deployment_id
    );
    assert!(after.site(other).is_ok());
    f.service.shutdown().await.unwrap();
}

#[tokio::test]
async fn ambiguous_writes_fence_changes_until_exact_readback() {
    let mut f = Fixture::new().await;
    let api = f.service.workspace.clone();
    f.db.fail_next(1, Fault::Before);
    assert!(api.create_site(f.input.clone()).await.is_err());
    assert!(f.engine.list().await.unwrap().is_empty());
    f.db.fail_next(2, Fault::After);
    let site = api.create_site(f.input.clone()).await.unwrap().site_id;
    let first = f.db.load().await.unwrap().site(site).unwrap().clone();
    f.db.fail_next(2, Fault::Before);
    assert!(api.redeploy(site, &f.input.source).await.is_err());
    f.settle().await;
    assert_eq!(f.engine.list().await.unwrap(), [first.deployment_id]);
    f.db.fail_next(2, Fault::Indeterminate);
    assert!(matches!(
        api.redeploy(site, &f.input.source).await,
        Err(Error::SitesUnconfirmed)
    ));
    assert_eq!(api.snapshot().availability, SitesAvailability::Unconfirmed);
    assert_eq!(api.snapshot().sites[0].config, first);
    assert_eq!(f.engine.list().await.unwrap().len(), 2);
    assert!(matches!(
        api.delete_site(site).await,
        Err(Error::SitesUnconfirmed)
    ));
    f.db.unreadable.store(false, Ordering::SeqCst);
    let actual = f.db.load().await.unwrap();
    f.db.document.lock().unwrap().revision += 1;
    assert!(matches!(
        api.retry_pending().await,
        Err(Error::SitesUnconfirmed)
    ));
    *f.db.document.lock().unwrap() = actual.clone();
    api.retry_pending().await.unwrap();
    f.settle().await;
    let final_id = actual.site(site).unwrap().deployment_id;
    assert_ne!(first.deployment_id, final_id);
    assert_eq!(f.engine.list().await.unwrap(), [final_id]);
    f.service.shutdown().await.unwrap();
}

#[tokio::test]
async fn activation_failure_protects_both_copies_until_retry() {
    let mut f = Fixture::new().await;
    let api = f.service.workspace.clone();
    let original = api
        .create_site(CreateSite {
            start_now: true,
            ..f.input.clone()
        })
        .await
        .unwrap()
        .run
        .unwrap();
    f.engine.fail_activate.store(true, Ordering::SeqCst);
    let change = api
        .redeploy(original.site_id, &f.input.source)
        .await
        .unwrap();
    assert_eq!(change.issue, Some(SiteIssueKind::ActivationPending));
    assert_eq!(change.run.unwrap(), original);
    let saved = api.snapshot().sites[0].config.deployment_id;
    assert_ne!(original.deployment_id, saved);
    assert_eq!(f.engine.list().await.unwrap().len(), 2);
    assert!(matches!(
        api.export_site(original.site_id, "unused").await,
        Err(Error::Busy)
    ));
    api.retry_pending().await.unwrap();
    f.settle().await;
    let active = api.snapshot().sites[0].run.clone().unwrap();
    assert_eq!(active.id, original.id);
    assert_eq!(active.deployment_id, saved);
    assert_eq!(f.engine.list().await.unwrap(), [saved]);
    f.db.fail_next(1, Fault::Before);
    assert!(api.delete_site(original.site_id).await.is_err());
    assert!(api.snapshot().sites[0].run.is_none());
    assert_eq!(f.engine.list().await.unwrap(), [saved]);
    f.service.shutdown().await.unwrap();
}

#[tokio::test]
async fn unsuccessful_first_port_commit_stops_the_provisional_listener() {
    let mut f = Fixture::new().await;
    let api = f.service.workspace.clone();
    let id = api.create_site(f.input.clone()).await.unwrap().site_id;
    f.db.fail_next(1, Fault::Before);
    assert!(api.start_site(id).await.is_err());
    assert!(api.snapshot().sites[0].config.port.is_none());
    assert!(f.engine.sites.snapshot().runs.is_empty());
    let port = api.start_site(id).await.unwrap().address.port();
    assert_eq!(api.snapshot().sites[0].config.port, Some(port));
    api.stop_site(api.snapshot().sites[0].run.as_ref().unwrap().id)
        .await
        .unwrap();
    api.update_site(
        id,
        SitePatch {
            port: Some(None),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_ne!(api.start_site(id).await.unwrap().address.port(), port);
    f.service.shutdown().await.unwrap();
}

#[test]
fn malformed_catalogs_are_rejected() {
    let mut doc = Catalog::default();
    let config = super::domain::config::SiteConfig::new(
        &CreateSite {
            name: "A".into(),
            port: Some(5211),
            ..Default::default()
        },
        0,
    );
    doc.select(config.clone());
    let roundtrip: Catalog = serde_json::from_str(&serde_json::to_string(&doc).unwrap()).unwrap();
    assert_eq!(doc, roundtrip);
    doc.validate().unwrap();
    doc.sites.push(config.clone());
    assert!(doc.validate().is_err());
    doc.sites.pop();
    doc.retired_ports.push(5211);
    assert!(doc.validate().is_err());
    doc.retired_ports.clear();
    doc.reclaim.push(config.copy());
    assert!(doc.validate().is_err());
    doc.reclaim.clear();
    doc.version = 2;
    assert!(doc.validate().is_err());
}

#[test]
fn caller_cancellation_during_prepare_releases_only_the_registered_target() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap()
        .block_on(async {
            let mut f = Fixture::new().await;
            let api = f.service.workspace.clone();
            let mut state = api.subscribe();
            let id = api.create_site(f.input.clone()).await.unwrap().site_id;
            let original = api.snapshot().sites[0].config.deployment_id;
            f.engine.pause.store(true, Ordering::SeqCst);
            let writer = api.clone();
            let source = f.input.source.clone();
            let task = tokio::spawn(async move { writer.redeploy(id, source).await });
            tokio::time::timeout(Duration::from_secs(5), f.engine.entered.notified())
                .await
                .unwrap();
            // The reservation has committed. Let the engine register its
            // operation, but hold the file worker until cancellation arrives.
            let (release, gate) = std::sync::mpsc::channel();
            let worker = tokio::task::spawn_blocking(move || gate.recv());
            f.engine.resume.notify_one();
            let operation = tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    if let Some(op) = state.borrow_and_update().operations.first() {
                        break op.id;
                    }
                    state.changed().await.unwrap();
                }
            })
            .await
            .unwrap();
            api.cancel_deployment(operation).await.unwrap();
            release.send(()).unwrap();
            worker.await.unwrap().unwrap();
            assert!(matches!(
                task.await.unwrap(),
                Err(Error::Sites(SitesError::Cancelled))
            ));
            f.settle().await;
            assert_eq!(f.engine.list().await.unwrap(), [original]);
            f.service.shutdown().await.unwrap();
        });
}

#[tokio::test]
async fn feature_shutdown_retains_owner_and_coordinator_on_timeout() {
    use super::ports::engine::EngineOwner;
    struct Once {
        inner: Box<dyn EngineOwner>,
        first: bool,
    }
    impl EngineOwner for Once {
        fn shutdown(&mut self) -> PortFuture<'_, ()> {
            if std::mem::take(&mut self.first) {
                return Box::pin(async { Err(SitesError::ShutdownTimeout.into()) });
            }
            self.inner.shutdown()
        }
    }
    let mut f = Fixture::new().await;
    let inner = f.service.owner.take().unwrap();
    f.service.owner = Some(Box::new(Once { inner, first: true }));
    let api = f.service.workspace.clone();
    let run = api
        .create_site(CreateSite {
            start_now: true,
            ..f.input.clone()
        })
        .await
        .unwrap()
        .run
        .unwrap();
    assert!(matches!(
        f.service.shutdown().await,
        Err(Error::Sites(SitesError::ShutdownTimeout))
    ));
    assert!(f.service.owner.is_some() && f.service.task.is_some());
    assert!(matches!(
        api.delete_site(run.site_id).await,
        Err(Error::Stopped)
    ));
    f.service.shutdown().await.unwrap();
    assert!(api.snapshot().sites[0].run.is_none());
    assert!(api.snapshot().closing);
}
