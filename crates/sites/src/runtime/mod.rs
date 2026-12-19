mod catalog;
mod deployments;
mod lifecycle;
mod runs;

use crate::{
    backend::{Deployment, files::Repository},
    model::*,
    options::SitesOptions,
    subscription::{DeploymentTask, Publisher, SitesSnapshot},
};
use catalog::Catalog;
use deployments::Import;
use runs::Active;
use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;

pub(crate) type Reply<T> = oneshot::Sender<Result<T>>;

pub(crate) enum Command {
    Inspect(PathBuf, Reply<SiteInspection>),
    Prepare(SiteId, DeploymentId, PathBuf, Reply<DeploymentTask>),
    Status(DeploymentId, Reply<DeploymentStatus>),
    Cancel(OperationId, Reply<()>),
    List(Reply<Vec<DeploymentId>>),
    Info(DeploymentId, Reply<DeploymentInfo>),
    Export(DeploymentId, PathBuf, Reply<()>),
    Remove(DeploymentId, Reply<()>),
    Start(StartSite, Reply<SiteRun>),
    Activate(RunId, DeploymentId, Reply<SiteRun>),
    Stop(RunId, Reply<()>),
}

enum Finished {
    Import(OperationId, Result<Deployment>),
    Run(RunId, Result<()>),
    Probed(
        DeploymentId,
        Reply<DeploymentStatus>,
        Result<Option<SiteId>>,
    ),
    Removed(DeploymentId, Reply<()>, Result<()>),
    Background,
}

pub(crate) struct Manager {
    repository: Arc<Repository>,
    catalog: Catalog,
    imports: BTreeMap<OperationId, Import>,
    runs: BTreeMap<RunId, Active>,
    tasks: JoinSet<Finished>,
    progress: mpsc::Sender<DeploymentProgress>,
    updates: mpsc::Receiver<DeploymentProgress>,
    views: Publisher,
    stop: CancellationToken,
    drain_timeout: Duration,
}

impl Manager {
    pub async fn open(
        options: SitesOptions,
        views: Publisher,
        stop: CancellationToken,
    ) -> Result<Self> {
        let (repository, catalog) = blocking(move || {
            let repository = Repository::open(&options.root)?;
            let catalog = Catalog::load(&repository)?;
            Ok((Arc::new(repository), catalog))
        })
        .await?;
        let (progress, updates) = mpsc::channel(options.queue_capacity);
        Ok(Self {
            repository,
            catalog,
            imports: BTreeMap::new(),
            runs: BTreeMap::new(),
            tasks: JoinSet::new(),
            progress,
            updates,
            views,
            stop,
            drain_timeout: options.drain_timeout,
        })
    }

    pub async fn run(mut self, mut commands: mpsc::Receiver<Command>) -> Result<()> {
        while !self.stop.is_cancelled() {
            tokio::select! {
                _ = self.stop.cancelled() => break,
                request = commands.recv() => match request {
                    Some(request) => self.dispatch(request),
                    None => break,
                },
                Some(update) = self.updates.recv() => self.update_progress(update),
                Some(result) = self.tasks.join_next(), if !self.tasks.is_empty() => {
                    match result {
                        Ok(done) => self.finish(done),
                        Err(_) => {
                            self.stop.cancel();
                            self.close(commands).await?;
                            return Err(SitesError::WorkerFailed);
                        }
                    }
                }
            }
        }
        self.close(commands).await
    }

    fn dispatch(&mut self, request: Command) {
        match request {
            Command::Inspect(path, reply) => self.inspect(path, reply),
            Command::Status(id, reply) => self.probe(id, reply),
            Command::Prepare(site, target, source, reply) => {
                let _ = reply.send(self.prepare(site, target, source));
            }
            Command::Cancel(id, reply) => {
                let _ = reply.send(self.cancel(id));
            }
            Command::List(reply) => {
                let _ = reply.send(Ok(self.catalog.ids()));
            }
            Command::Info(id, reply) => {
                let _ = reply.send(self.catalog.get(id).map(|d| d.info().clone()));
            }
            Command::Export(id, path, reply) => self.export(id, path, reply),
            Command::Remove(id, reply) => self.remove(id, reply),
            Command::Start(request, reply) => {
                let _ = reply.send(self.start(request));
            }
            Command::Activate(run, id, reply) => {
                let _ = reply.send(self.activate(run, id));
            }
            Command::Stop(id, reply) => self.stop_run(id, reply),
        }
    }

    fn finish(&mut self, done: Finished) {
        match done {
            Finished::Import(id, result) => self.finish_import(id, result),
            Finished::Run(id, result) => self.finish_run(id, result),
            Finished::Removed(id, reply, result) => self.finish_removal(id, reply, result),
            Finished::Probed(id, reply, result) => {
                let _ = reply.send(self.status(id, result));
            }
            Finished::Background => {}
        }
    }

    fn publish(&self) {
        self.views.publish(SitesSnapshot {
            closing: self.stop.is_cancelled(),
            operations: self
                .imports
                .values()
                .map(|op| op.progress.clone())
                .collect(),
            runs: self.runs.values().map(|run| run.view.clone()).collect(),
        });
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| SitesError::WorkerFailed)?
}
