use super::{
    api::{Request, SitesWorkspace},
    deployment::Pending,
    persistence::Store,
    service::SitesFeatureService,
};
use crate::{
    Error, Result,
    contracts::sites::*,
    features::sites::{
        domain::{config::CopyRef, views::*},
        ports::{
            engine::{Engine, EngineOwner},
            repository::Repository,
        },
    },
    message::Reply,
    publish::Publish,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;

pub(super) enum Finished {
    Prepared(CopyRef, Result<DeploymentInfo>),
    Removed(CopyRef, Result<()>),
    Background,
}

/// One writer applies short decisions to the latest catalog. File work and
/// reader drains run independently and always report back to this owner.
pub(crate) struct Runtime {
    pub(super) store: Store,
    pub(super) engine: Arc<dyn Engine>,
    pub(super) live: watch::Receiver<SitesSnapshot>,
    pub(super) pending: BTreeMap<SiteId, Pending>,
    pub(super) cleaning: BTreeSet<DeploymentId>,
    pub(super) tasks: JoinSet<Finished>,
    pub(super) issues: Vec<SiteIssue>,
    pub(super) stop: CancellationToken,
    views: watch::Sender<SitesWorkspaceSnapshot>,
}

impl Runtime {
    pub(crate) async fn launch(
        repository: Arc<dyn Repository>,
        engine: Arc<dyn Engine>,
        owner: Box<dyn EngineOwner>,
    ) -> SitesFeatureService {
        let (inbox, commands) = mpsc::channel(64);
        let (freeze, frozen) = oneshot::channel();
        let (views, receiver) = watch::channel(SitesWorkspaceSnapshot::default());
        let stop = CancellationToken::new();
        let mut runtime = Self {
            store: Store::new(repository),
            live: engine.subscribe(),
            engine,
            views,
            stop: stop.clone(),
            pending: BTreeMap::new(),
            cleaning: BTreeSet::new(),
            issues: vec![],
            tasks: JoinSet::new(),
        };
        let _ = runtime.recover().await;
        runtime.publish();
        SitesFeatureService {
            workspace: SitesWorkspace {
                inbox: Some(inbox),
                views: receiver,
            },
            owner: Some(owner),
            task: Some(tokio::spawn(runtime.run(commands, freeze))),
            frozen: Some(frozen),
            stop,
        }
    }

    async fn run(mut self, mut inbox: mpsc::Receiver<Request>, frozen: oneshot::Sender<()>) {
        while !self.stop.is_cancelled() {
            tokio::select! {
                _ = self.stop.cancelled() => break,
                request = inbox.recv() => match request {
                    Some(request) => self.dispatch(request).await,
                    None => break,
                },
                change = self.live.changed() => {
                    if change.is_err() {
                        if !self.stop.is_cancelled() {
                            self.store.availability = SitesAvailability::Unavailable;
                            self.issue(None, None, SiteIssueKind::EngineStopped);
                        }
                        break;
                    }
                    self.publish();
                }
                Some(done) = self.tasks.join_next(), if !self.tasks.is_empty() => {
                    match done {
                        Ok(done) => self.finish(done).await,
                        Err(_) => {
                            self.store.availability = SitesAvailability::Unavailable;
                            self.issue(None, None, SiteIssueKind::EngineStopped);
                            break;
                        }
                    }
                }
            }
        }
        self.stop.cancel();
        drop(inbox);
        let _ = frozen.send(());
        self.publish();
        while let Some(done) = self.tasks.join_next().await {
            if let Ok(done) = done {
                self.finish(done).await;
            }
        }
        // The owner closes the engine concurrently. Publish its final state
        // even if no import or cleanup task was pending at shutdown.
        while self.live.changed().await.is_ok() {
            self.publish();
        }
        self.publish();
    }

    async fn finish(&mut self, done: Finished) {
        match done {
            Finished::Prepared(copy, result) => self.complete_import(copy, result).await,
            Finished::Removed(copy, result) => self.complete_cleanup(copy, result).await,
            Finished::Background => {}
        }
    }

    async fn dispatch(&mut self, request: Request) {
        match request {
            Request::Create(input, reply) => self.create(input, reply).await,
            Request::Redeploy(site, source, reply) => self.redeploy(site, source, reply).await,
            Request::Update(site, patch, reply) => {
                let result = self.update(site, patch).await;
                self.answer(reply, result);
            }
            Request::Delete(site, reply) => {
                let result = self.delete(site).await;
                self.answer(reply, result);
            }
            Request::Start(site, reply) => {
                let result = self.start(site).await;
                self.answer(reply, result);
            }
            Request::Stop(id, reply) => {
                let result = self.stop_run(id).await;
                self.answer(reply, result);
            }
            Request::Retry(reply) => {
                let result = self.recover().await;
                self.answer(reply, result);
            }
            Request::Cancel(id, reply) => {
                let _ = reply.send(self.engine.cancel(id).await);
            }
            Request::Inspect(source, reply) => {
                let engine = self.engine.clone();
                self.tasks.spawn(async move {
                    let _ = reply.send(engine.inspect(source).await);
                    Finished::Background
                });
            }
            Request::Export(site, path, reply) => match self.export_target(site).await {
                Ok(id) => {
                    let engine = self.engine.clone();
                    self.tasks.spawn(async move {
                        let _ = reply.send(engine.export(id, path).await);
                        Finished::Background
                    });
                }
                Err(error) => {
                    self.answer(reply, Err(error));
                }
            },
        }
    }

    pub(super) fn run_for(&self, site: SiteId) -> Option<SiteRun> {
        self.live
            .borrow()
            .runs
            .iter()
            .find(|r| r.site_id == site)
            .cloned()
    }

    pub(super) fn admit(&self, site: SiteId) -> Result<()> {
        if self.stop.is_cancelled() {
            return Err(Error::Stopped);
        }
        self.store.ready()?;
        if self.pending.contains_key(&site) {
            return Err(Error::Busy);
        }
        Ok(())
    }

    pub(super) fn issue(
        &mut self,
        site_id: Option<SiteId>,
        deployment_id: Option<DeploymentId>,
        kind: SiteIssueKind,
    ) {
        let issue = SiteIssue {
            site_id,
            deployment_id,
            kind,
        };
        if !self.issues.contains(&issue) {
            self.issues.push(issue);
        }
    }

    pub(super) fn change(&self, site_id: SiteId, issue: Option<SiteIssueKind>) -> SiteChange {
        SiteChange {
            site_id,
            run: self.run_for(site_id),
            issue,
        }
    }

    pub(super) fn answer<T>(&self, reply: Reply<T>, result: Result<T>) {
        self.publish();
        let _ = reply.send(result);
    }

    pub(super) fn publish(&self) {
        let live = self.live.borrow().clone();
        let mut issues = self.issues.clone();
        if self.store.availability == SitesAvailability::Unconfirmed {
            issues.push(SiteIssue {
                site_id: None,
                deployment_id: None,
                kind: SiteIssueKind::Unconfirmed,
            });
        }
        self.views.publish_revised(SitesWorkspaceSnapshot {
            revision: 0,
            availability: self.store.availability,
            sites: self
                .store
                .current
                .sites
                .iter()
                .map(|config| SiteView {
                    config: config.clone(),
                    run: live.runs.iter().find(|r| r.site_id == config.id).cloned(),
                })
                .collect(),
            operations: live.operations,
            reclaim: self.store.current.reclaim.clone(),
            issues,
            closing: self.stop.is_cancelled() || live.closing,
        });
    }
}
