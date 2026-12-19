use super::{Finished, Manager, Reply};
use crate::{
    backend::{Current, http::Server},
    model::*,
    subscription::SitesEvent,
};
use tokio_util::sync::CancellationToken;

pub(super) struct Active {
    pub view: SiteRun,
    current: Current,
    stop: CancellationToken,
    waiters: Vec<Reply<()>>,
}

impl Active {
    pub fn begin_stop(&mut self) {
        self.view.state = RunState::Stopping;
        self.stop.cancel();
    }
}

impl Manager {
    pub(super) fn start(&mut self, request: StartSite) -> Result<SiteRun> {
        if self
            .runs
            .values()
            .any(|run| run.view.site_id == request.site_id)
        {
            return Err(SitesError::Busy);
        }
        let current = Current::new(
            self.catalog
                .for_site(request.site_id, request.deployment_id)?,
        );
        let server = Server::bind(request.port, request.routing, current.clone())?;
        let id = RunId::new();
        let view = SiteRun {
            id,
            site_id: request.site_id,
            deployment_id: request.deployment_id,
            address: server.address(),
            routing: request.routing,
            state: RunState::Running,
        };
        let stop = self.stop.child_token();
        self.runs.insert(
            id,
            Active {
                view: view.clone(),
                current,
                stop: stop.clone(),
                waiters: vec![],
            },
        );
        let grace = self.drain_timeout;
        self.tasks
            .spawn(async move { Finished::Run(id, server.run(stop, grace).await) });
        self.publish();
        Ok(view)
    }

    pub(super) fn activate(&mut self, run: RunId, id: DeploymentId) -> Result<SiteRun> {
        let active = self.runs.get_mut(&run).ok_or(SitesError::NotFound)?;
        if active.view.state == RunState::Stopping {
            return Err(SitesError::Busy);
        }
        active
            .current
            .replace(self.catalog.for_site(active.view.site_id, id)?);
        active.view.deployment_id = id;
        let view = active.view.clone();
        self.publish();
        Ok(view)
    }

    pub(super) fn stop_run(&mut self, id: RunId, reply: Reply<()>) {
        let Some(run) = self.runs.get_mut(&id) else {
            let _ = reply.send(Err(SitesError::NotFound));
            return;
        };
        run.waiters.push(reply);
        run.begin_stop();
        self.publish();
    }

    pub(super) fn finish_run(&mut self, id: RunId, result: Result<()>) {
        let run = self.runs.remove(&id).expect("registered run");
        self.publish();
        self.views.notify(SitesEvent::RunFinished {
            id,
            result: result.clone(),
        });
        for reply in run.waiters {
            let _ = reply.send(result.clone());
        }
    }
}
